// The layers of a small U-Net for a browser's worker, four numbers at a time. Built into
// fieldnet.wasm, which is kept beside this file:
//   clang --target=wasm32 -O3 -msimd128 -nostdlib -fno-builtin -Wl,--no-entry \
//     -Wl,--export-dynamic -Wl,-z,stack-size=16384 -o fieldnet.wasm fieldnet.c
// The same layers in Rust, for the desktop: crates/ui-egui/src/cropmonitor/net.rs.
// A picture is its channels one after another, each `h` rows of `w` numbers.
#include <wasm_simd128.h>

#define API __attribute__((visibility("default")))
#define AT(p) wasm_v128_load(p)

extern unsigned char __heap_base;
API unsigned heap(void) { return (unsigned)&__heap_base; }

// Three by three, a border of nothing round the picture. `room`: ci * (h + 2) * (w + 2) numbers.
API void conv3(const float *in, int ci, int h, int w, const float *k, const float *b, int co, float *out, float *room) {
  const int rw = w + 2, rh = h + 2;
  for (int i = 0; i < ci * rh * rw; i++) room[i] = 0;
  for (int c = 0; c < ci; c++)
    for (int y = 0; y < h; y++) {
      float *to = room + (c * rh + y + 1) * rw + 1;
      const float *from = in + (c * h + y) * w;
      for (int x = 0; x < w; x++) to[x] = from[x];
    }
  for (int y = 0; y < h; y++)
    for (int o = 0; o < co; o++) {
      float *row = out + (o * h + y) * w;
      for (int x = 0; x < w; x++) row[x] = b[o];
      const float *q = k + o * ci * 9;
      for (int c = 0; c < ci; c++, q += 9) {
        const float *r0 = room + (c * rh + y) * rw, *r1 = r0 + rw, *r2 = r1 + rw;
        v128_t k0 = wasm_f32x4_splat(q[0]), k1 = wasm_f32x4_splat(q[1]), k2 = wasm_f32x4_splat(q[2]);
        v128_t k3 = wasm_f32x4_splat(q[3]), k4 = wasm_f32x4_splat(q[4]), k5 = wasm_f32x4_splat(q[5]);
        v128_t k6 = wasm_f32x4_splat(q[6]), k7 = wasm_f32x4_splat(q[7]), k8 = wasm_f32x4_splat(q[8]);
        int x = 0;
        for (; x + 4 <= w; x += 4) {
          v128_t s = AT(row + x);
          s = wasm_f32x4_add(s, wasm_f32x4_mul(k0, AT(r0 + x)));
          s = wasm_f32x4_add(s, wasm_f32x4_mul(k1, AT(r0 + x + 1)));
          s = wasm_f32x4_add(s, wasm_f32x4_mul(k2, AT(r0 + x + 2)));
          s = wasm_f32x4_add(s, wasm_f32x4_mul(k3, AT(r1 + x)));
          s = wasm_f32x4_add(s, wasm_f32x4_mul(k4, AT(r1 + x + 1)));
          s = wasm_f32x4_add(s, wasm_f32x4_mul(k5, AT(r1 + x + 2)));
          s = wasm_f32x4_add(s, wasm_f32x4_mul(k6, AT(r2 + x)));
          s = wasm_f32x4_add(s, wasm_f32x4_mul(k7, AT(r2 + x + 1)));
          s = wasm_f32x4_add(s, wasm_f32x4_mul(k8, AT(r2 + x + 2)));
          wasm_v128_store(row + x, s);
        }
        for (; x < w; x++)
          row[x] += q[0] * r0[x] + q[1] * r0[x + 1] + q[2] * r0[x + 2] + q[3] * r1[x] + q[4] * r1[x + 1] + q[5] * r1[x + 2] +
                    q[6] * r2[x] + q[7] * r2[x + 1] + q[8] * r2[x + 2];
      }
    }
}

// One by one.
API void conv1(const float *in, int ci, int n, const float *k, const float *b, int co, float *out) {
  for (int o = 0; o < co; o++) {
    float *to = out + o * n;
    for (int i = 0; i < n; i++) to[i] = b[o];
    for (int c = 0; c < ci; c++) {
      const float q = k[o * ci + c], *from = in + c * n;
      for (int i = 0; i < n; i++) to[i] += q * from[i];
    }
  }
}

// Twice the size: each number spread over two by two. Kernels are ci by co.
API void up2(const float *in, int ci, int h, int w, const float *k, const float *b, int co, float *out) {
  for (int o = 0; o < co; o++) {
    float *to = out + o * 4 * h * w;
    for (int i = 0; i < 4 * h * w; i++) to[i] = b[o];
    for (int c = 0; c < ci; c++) {
      const float *q = k + (c * co + o) * 4;
      for (int y = 0; y < h; y++) {
        const float *from = in + (c * h + y) * w;
        float *r0 = to + 4 * y * w, *r1 = r0 + 2 * w;
        for (int x = 0; x < w; x++) {
          r0[2 * x] += q[0] * from[x];
          r0[2 * x + 1] += q[1] * from[x];
          r1[2 * x] += q[2] * from[x];
          r1[2 * x + 1] += q[3] * from[x];
        }
      }
    }
  }
}

// Half the size: the greatest of two by two.
API void pool2(const float *in, int c, int h, int w, float *out) {
  for (int i = 0; i < c; i++)
    for (int y = 0; y + 1 < h; y += 2) {
      const float *a = in + (i * h + y) * w, *b = a + w;
      for (int x = 0; x + 1 < w; x += 2) {
        float m = a[x] > a[x + 1] ? a[x] : a[x + 1], n = b[x] > b[x + 1] ? b[x] : b[x + 1];
        *out++ = m > n ? m : n;
      }
    }
}

API void relu(float *a, int n) {
  for (int i = 0; i < n; i++) a[i] = a[i] > 0 ? a[i] : 0;
}
