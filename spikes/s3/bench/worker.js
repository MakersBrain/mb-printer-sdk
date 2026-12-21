// SPDX-License-Identifier: AGPL-3.0-or-later
// Spike S3: worker host. Receives the module the page compiled, so the module
// is compiled once and instantiated in both hosts.
import { firstCall, loadInputs } from '/bench/calls.js';

self.onmessage = async ({ data: { variant, module, compile } }) => {
  if (compile) {
    // compile=worker: the worker compiles and posts the module to the page.
    const t = performance.now();
    const compiled = await WebAssembly.compileStreaming(fetch(compile));
    self.postMessage({ module: compiled, workerCompileMs: performance.now() - t });
    return;
  }
  try {
    const inputs = await loadInputs();
    const glue = await import(`/out/${variant}/pkg/mb_printer_wasm.js`);
    let t = performance.now();
    await glue.default({ module_or_path: module });
    const workerInstantiateMs = performance.now() - t;
    t = performance.now();
    firstCall(variant, glue, inputs);
    const workerFirstCallMs = performance.now() - t;
    self.postMessage({ workerInstantiateMs, workerFirstCallMs });
  } catch (error) {
    self.postMessage({ workerError: String(error?.stack ?? error) });
  }
};
