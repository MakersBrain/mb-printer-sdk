// SPDX-License-Identifier: AGPL-3.0-or-later
// Lays out a frames file with a wasm build in Node and compares line starts, ends, widths and
// shrink scale with the native `s2-outputs lines` output, so the canvas (wasm) and the PDF and
// thermal backends (native) are known to draw the same lines.
//   node wasm-vs-native.mjs <engine> <set>    reads ../data/frames-<set>.json, ../data/lines-<engine>-<set>.json
import { readFileSync } from 'node:fs';
import { parse } from './engine.js';

const [engine, set] = process.argv.slice(2);
const root = new URL('../', import.meta.url);
const { instance } = await WebAssembly.instantiate(readFileSync(new URL(`wasm/${engine}.wasm`, root)), {});
const x = instance.exports;
x.s2_init();
const put = (b) => {
  const p = x.s2_alloc(b.length);
  new Uint8Array(x.memory.buffer, p, b.length).set(b);
  return p;
};
for (const f of ['dejavu-sans-400.ttf', 'dejavu-sans-700.ttf']) {
  const b = readFileSync(new URL(`fonts/${f}`, root));
  x.s2_add_font(put(b), b.length);
}
const json = readFileSync(new URL(`data/frames-${set}.json`, root));
const n = x.s2_layout(put(json), json.length);
const laid = parse(new Float32Array(x.memory.buffer, x.s2_out_ptr(), n));
const native = JSON.parse(readFileSync(new URL(`data/lines-${engine}-${set}.json`, root), 'utf8'));
let same = 0, widthErr = 0;
for (const [i, l] of laid.entries()) {
  const a = JSON.stringify(l.lines.map((q) => [q.start, q.end]));
  const b = JSON.stringify(native[i].lines);
  if (a === b && Math.abs(l.scale - native[i].scale) < 1e-6) same++;
  for (const [k, q] of l.lines.entries()) widthErr = Math.max(widthErr, Math.abs(q.width - (native[i].widths[k] ?? NaN)) || 0);
}
console.log(`${engine} ${set}: ${same}/${laid.length} frames with the same lines and scale; max line width difference ${widthErr.toFixed(3)} um`);
