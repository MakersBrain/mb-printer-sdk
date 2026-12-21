// SPDX-License-Identifier: AGPL-3.0-or-later
// Spike S3: drives headless Chromium through cold and warm starts of each
// variant. Each cold start uses a fresh profile (empty HTTP cache, code cache
// and Cache Storage); the warm start relaunches the browser on that profile,
// so V8 can only reuse what it wrote to disk. CPU throttling is CDP
// Emulation.setCPUThrottlingRate on the page.
//
// Usage (web dev shell): node run.mjs <port> <runs> <rates> <http variants> [sw variants]
//   rates and variants are comma-separated, e.g. 1,4 full-shipped,v-text-shipped
// Writes one JSON line per measurement to stdout.
import { mkdtemp, readdir, rm, stat } from 'node:fs/promises';
import { loadavg, tmpdir } from 'node:os';
import { join } from 'node:path';

const { chromium } = await import(
  process.env.PLAYWRIGHT_CORE ??
    new URL('../../../../mb-studio/node_modules/playwright-core/index.mjs', import.meta.url).href
);
const [port, runs, rates, httpVariants, swVariants = ''] = process.argv.slice(2);
const origin = `http://127.0.0.1:${port}`;
const linger = Number(process.env.LINGER_MS ?? 5000);
const scratch = process.env.BENCH_TMP ?? tmpdir();
const list = (text) => text.split(',').filter(Boolean);

async function open(dir, rate) {
  const context = await chromium.launchPersistentContext(dir, {
    executablePath: process.env.CHROMIUM_PATH,
    headless: true,
    // CHROMIUM_ARGS: extra switches, space-separated (for the code cache checks).
    args: (process.env.CHROMIUM_ARGS ?? '').split(' ').filter(Boolean),
  });
  const page = context.pages()[0] ?? (await context.newPage());
  if (rate > 1) {
    const cdp = await context.newCDPSession(page);
    await cdp.send('Emulation.setCPUThrottlingRate', { rate });
  }
  return { context, page };
}

async function result(page, url) {
  if (url) await page.goto(url);
  else await page.reload();
  await page.waitForFunction(() => window.__result, null, { timeout: 180000 });
  const value = await page.evaluate(() => window.__result);
  if (value.error || value.workerError) throw new Error(value.error ?? value.workerError);
  return value;
}

/** Bytes under a profile folder, 0 when it does not exist. */
async function bytes(path) {
  try {
    let total = 0;
    for (const entry of await readdir(path, { recursive: true, withFileTypes: true })) {
      if (entry.isFile()) total += (await stat(join(entry.parentPath, entry.name))).size;
    }
    return total;
  } catch {
    return 0;
  }
}

async function caches(dir) {
  return {
    wasmCodeCacheBytes: await bytes(join(dir, 'Default', 'Code Cache', 'wasm')),
    cacheStorageBytes: await bytes(join(dir, 'Default', 'Service Worker', 'CacheStorage')),
  };
}

function emit(kind, variant, rate, run, value) {
  console.log(JSON.stringify({ kind, variant, rate, run, load1: loadavg()[0], ...value }));
}

async function httpRun(variant, rate, run) {
  const dir = await mkdtemp(join(scratch, 's3-profile-'));
  const url = `${origin}/bench/page.html?v=${variant}${process.env.PAGE_QUERY ?? ''}`;
  try {
    let { context, page } = await open(dir, rate);
    const heat = process.env.HEAT ? `&heat=${process.env.HEAT}` : '';
    emit('cold', variant, rate, run, await result(page, url + heat));
    await page.waitForTimeout(linger);
    await context.close();
    const written = await caches(dir);
    ({ context, page } = await open(dir, rate));
    emit('warm', variant, rate, run, { ...written, ...(await result(page, url)) });
    await page.waitForTimeout(linger);
    emit('warm-reload', variant, rate, run, await result(page));
    await context.close();
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}

async function swRun(variant, rate, run) {
  const dir = await mkdtemp(join(scratch, 's3-profile-'));
  const url = `${origin}/bench/page.html?v=${variant}&sw=1`;
  try {
    let { context, page } = await open(dir, rate);
    await result(page, `${url}&phase=install`);
    emit('sw-first', variant, rate, run, await result(page, url));
    await page.waitForTimeout(linger);
    await context.close();
    const written = await caches(dir);
    ({ context, page } = await open(dir, rate));
    emit('sw-warm', variant, rate, run, { ...written, ...(await result(page, url)) });
    await context.setOffline(true);
    await fetch(`${origin}/__down`);
    try {
      emit('sw-offline', variant, rate, run, await result(page));
    } finally {
      await fetch(`${origin}/__up`);
    }
    await context.close();
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}

for (let run = 1; run <= Number(runs); run++) {
  for (const rate of list(rates).map(Number)) {
    for (const variant of list(httpVariants)) await httpRun(variant, rate, run);
    for (const variant of list(swVariants)) await swRun(variant, rate, run);
  }
}
