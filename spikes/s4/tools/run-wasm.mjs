// SPDX-License-Identifier: AGPL-3.0-or-later
// Run a spike WASM module in Node: copy the inputs in, generate the PDF, write it, time it.
// usage: node run-wasm.mjs <module.wasm> <font> <jpeg> <png> <package> <icc> <out.pdf> [runs]
import { readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";

const [wasmPath, font, jpeg, png, pkg, icc, out, runsArg] = process.argv.slice(2);
const runs = Number(runsArg ?? 7);
const t0 = performance.now();
const { instance } = await WebAssembly.instantiate(readFileSync(wasmPath), {});
const tInst = performance.now() - t0;
const e = instance.exports;
const inputs = [font, jpeg, png, pkg, icc].map((p) => readFileSync(p));
const times = [];
let pdf;
for (let i = 0; i < runs; i++) {
  const args = [];
  for (const bytes of inputs) {
    const ptr = e.s4_alloc(bytes.length);
    new Uint8Array(e.memory.buffer, ptr, bytes.length).set(bytes);
    args.push(ptr, bytes.length);
  }
  args.push(0, 0); // no placed PDF
  const t = performance.now();
  const status = e.s4_generate(...args);
  times.push(performance.now() - t);
  pdf = new Uint8Array(e.memory.buffer, e.s4_output_ptr(), e.s4_output_len()).slice();
  if (status !== 0) throw new Error(new TextDecoder().decode(pdf));
}
writeFileSync(out, pdf);
times.sort((a, b) => a - b);
const sha = createHash("sha256").update(pdf).digest("hex").slice(0, 16);
console.log(
  `${out}: ${pdf.length} bytes sha256 ${sha}; instantiate ${tInst.toFixed(1)} ms; ` +
    `generate median ${times[times.length >> 1].toFixed(1)} ms (min ${times[0].toFixed(1)}, max ${times.at(-1).toFixed(1)}, n=${runs}, first run included)`,
);
