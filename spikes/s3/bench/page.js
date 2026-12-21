// SPDX-License-Identifier: AGPL-3.0-or-later
// Spike S3: times one start of a variant in the inline host (this page), then
// hands the compiled module to a worker host. Query: v=<out dir>, sw=1 to go
// through the service worker, phase=install to only register it, heat=N to
// repeat the first call N times after timing it, compile=worker to have a
// worker compile the module and post it to the page, warm=1 to have that
// worker also make the inline call once before posting.
import { firstCall, loadInputs } from '/bench/calls.js';

const query = new URLSearchParams(location.search);
const variant = query.get('v');
const base = `/out/${variant}/pkg/`;
const wasmUrl = new URL(`${base}mb_printer_wasm_bg.wasm`, location.href).href;

async function install() {
  await navigator.serviceWorker.register('/sw.js', { scope: '/' });
  await navigator.serviceWorker.ready;
  if (!navigator.serviceWorker.controller) {
    await new Promise((resolve) => navigator.serviceWorker.addEventListener('controllerchange', resolve, { once: true }));
  }
  return { installed: true };
}

// Main-thread blocking: a MessageChannel ticker records the longest gap between
// two turns of the event loop while it runs. (The Long Tasks API reported
// nothing in the headless shell, even for a 139 ms synchronous call.)
function ticker() {
  const channel = new MessageChannel();
  let last = performance.now();
  let gap = 0;
  let running = true;
  channel.port1.onmessage = () => {
    const now = performance.now();
    gap = Math.max(gap, now - last);
    last = now;
    if (running) channel.port2.postMessage(0);
  };
  channel.port2.postMessage(0);
  return () => {
    running = false;
    return Math.max(gap, performance.now() - last);
  };
}

async function measure() {
  const result = { variant, controlled: Boolean(navigator.serviceWorker?.controller) };
  const inputs = await loadInputs();
  let t = performance.now();
  const glue = await import(`${base}mb_printer_wasm.js`);
  result.glueMs = performance.now() - t;

  const stopTicker = ticker();
  t = performance.now();
  let module;
  if (query.get('compile') === 'worker') {
    // The worker compiles; the page only receives the module and instantiates it.
    const compiler = new Worker('/bench/worker.js', { type: 'module' });
    const reply = await new Promise((resolve) => {
      compiler.onmessage = (event) => resolve(event.data);
      compiler.postMessage({ compile: wasmUrl, variant, warm: query.get('warm') === '1' });
    });
    module = reply.module;
    result.workerCompileMs = reply.workerCompileMs;
    result.workerWarmUpMs = reply.workerWarmUpMs;
    compiler.terminate();
  } else {
    module = await WebAssembly.compileStreaming(fetch(wasmUrl));
  }
  result.compileMs = performance.now() - t;
  result.longestMainThreadGapInCompileMs = stopTicker();
  const stopInstantiateTicker = ticker();
  t = performance.now();
  await glue.default({ module_or_path: module });
  result.instantiateMs = performance.now() - t;
  const instantiateGap = stopInstantiateTicker();
  t = performance.now();
  result.check = firstCall(variant, glue, inputs);
  result.firstCallMs = performance.now() - t;
  // The first call is synchronous, so its whole duration is a main-thread stall.
  result.longestStallThroughFirstCallMs = Math.max(
    result.longestMainThreadGapInCompileMs,
    instantiateGap,
    result.firstCallMs,
  );
  t = performance.now();
  firstCall(variant, glue, inputs);
  result.secondCallMs = performance.now() - t;
  result.inlineReadyMs = result.compileMs + result.instantiateMs + result.firstCallMs;
  // heat=N: keep calling, so V8 tiers the hot functions up to TurboFan and may
  // write them to its code cache before the browser closes.
  const heat = Number(query.get('heat') ?? 0);
  if (heat) {
    t = performance.now();
    for (let i = 0; i < heat; i++) firstCall(variant, glue, inputs);
    result.heatCalls = heat;
    result.heatMs = performance.now() - t;
  }

  const entry = performance.getEntriesByName(wasmUrl).at(-1);
  if (entry) {
    result.transferSize = entry.transferSize;
    result.decodedBodySize = entry.decodedBodySize;
    result.deliveryType = entry.deliveryType ?? '';
    result.viaWorker = entry.workerStart > 0;
  }

  // Worker host: the page posts the compiled module; the worker instantiates it
  // and makes the same first call. Timed in the worker, plus the round trip.
  t = performance.now();
  const worker = new Worker('/bench/worker.js', { type: 'module' });
  const reply = await new Promise((resolve, reject) => {
    worker.onmessage = (event) => resolve(event.data);
    worker.onerror = (event) => reject(new Error(event.message));
    worker.postMessage({ variant, module });
  });
  result.workerRoundTripMs = performance.now() - t;
  Object.assign(result, reply);
  worker.terminate();
  return result;
}

(query.get('phase') === 'install' ? install() : measure())
  .then((result) => {
    window.__result = result;
    document.getElementById('out').textContent = JSON.stringify(result, null, 2);
  })
  .catch((error) => {
    window.__result = { error: String(error?.stack ?? error) };
  });
