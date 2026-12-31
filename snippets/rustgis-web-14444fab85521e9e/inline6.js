
let mine = [];
export function field_net_start(source, code, net, weights, side, count, piece, done) {
  for (const w of mine) w.terminate();
  mine = [];
  const phone = matchMedia("(pointer: coarse)").matches;
  const n = Math.min(count, phone ? 2 : 4, Math.max(1, (navigator.hardwareConcurrency || 2) - 1));
  const address = URL.createObjectURL(new Blob([source], { type: "text/javascript" }));
  let next = 0;
  const give = (w) => {
    const k = next++;
    const image = piece(k);
    if (image) w.postMessage({ piece: k, side, image }, [image.buffer]);
    else w.terminate();
  };
  const set = JSON.parse(net);
  for (let i = 0; i < n; i++) {
    const w = new Worker(address);
    mine.push(w);
    w.onmessage = (e) => {
      const m = e.data;
      done(m.piece, m.out ? m.out.subarray(0, 2 * side * side) : null, m.error || "");
      if (m.error) w.terminate();
      else give(w);
    };
    w.onerror = (e) => { done(-1, null, e.message || "the field model's worker stopped"); e.preventDefault(); };
    w.postMessage({ net: set, code, weights });
    give(w);
  }
  URL.revokeObjectURL(address);
}
