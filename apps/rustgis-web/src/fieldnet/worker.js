// Runs a small U-Net on pieces of a picture in a worker: `net.steps` name its layers in order, each
// taking and giving pictures by number (see crates/ui-egui/src/cropmonitor/net.rs), and
// fieldnet.wasm works them out.
"use strict";
let use = null;

function ready(code, net, weights) {
  const { exports: x } = new WebAssembly.Instance(new WebAssembly.Module(code), {});
  let top = (x.heap() + 15) & ~15;
  const room = (n) => {
    const at = top;
    top = (top + n * 4 + 15) & ~15;
    const short = top - x.memory.buffer.byteLength;
    if (short > 0) x.memory.grow(Math.ceil(short / 65536));
    return at;
  };
  const w = room(weights.length);
  new Float32Array(x.memory.buffer, w, weights.length).set(weights);
  use = { x, room, w, net, at: [], pad: 0, size: 0 };
}

function run(side, image) {
  const { x, room, w, net, at } = use;
  // Every piece is the same size, so the pictures between layers are laid out once.
  if (use.size !== side) {
    if (use.size) throw new Error("the pieces must be of one size");
    let pad = 0;
    for (const p of net.pictures) at.push(room((p.channels * side * side) / (p.down * p.down)));
    for (const s of net.steps) if (s.op === "conv3") pad = Math.max(pad, s.ci * (side / net.pictures[s.from].down + 2) ** 2);
    use.pad = room(pad);
    use.size = side;
  }
  const all = () => new Float32Array(x.memory.buffer);
  all().set(image, at[0] / 4);
  for (const s of net.steps) {
    const p = net.pictures[s.from];
    const h = side / p.down;
    const from = at[s.from];
    const to = at[s.to];
    const k = w + 4 * s.k;
    const b = w + 4 * s.b;
    if (s.op === "conv3") x.conv3(from, s.ci, h, h, k, b, s.co, to, use.pad);
    else if (s.op === "conv1") x.conv1(from, s.ci, h * h, k, b, s.co, to);
    else if (s.op === "up2") x.up2(from, s.ci, h, h, k, b, s.co, to);
    else if (s.op === "pool2") x.pool2(from, p.channels, h, h, to);
    else if (s.op === "relu") x.relu(from, p.channels * h * h);
    else if (s.op === "join") {
      const n = p.channels * h * h;
      const q = net.pictures[s.with].channels * h * h;
      all().copyWithin(to / 4, from / 4, from / 4 + n);
      all().copyWithin(to / 4 + n, at[s.with] / 4, at[s.with] / 4 + q);
    }
  }
  const last = net.steps[net.steps.length - 1].to;
  const n = net.pictures[last].channels * side * side;
  return all().slice(at[last] / 4, at[last] / 4 + n);
}

self.onmessage = (e) => {
  const m = e.data;
  try {
    if (m.net) ready(m.code, m.net, m.weights);
    else {
      const out = run(m.side, m.image);
      self.postMessage({ piece: m.piece, out }, [out.buffer]);
    }
  } catch (err) {
    self.postMessage({ piece: m.piece === undefined ? -1 : m.piece, error: String((err && err.message) || err) });
  }
};
