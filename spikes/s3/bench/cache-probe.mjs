// SPDX-License-Identifier: AGPL-3.0-or-later
// Spike S3: does Chromium ever write a WASM code cache for the module? Launches
// the browser N times on one profile, each time loading the page with heat=H
// and lingering, and prints the code cache size on disk after each launch
// with the timings of that launch.
// Usage (web dev shell): node cache-probe.mjs <port> <variant> <launches> <heat> [sw]
import { mkdtemp, readdir, rm, stat } from 'node:fs/promises';
import { join } from 'node:path';

const { chromium } = await import(
  process.env.PLAYWRIGHT_CORE ??
    new URL('../../../../mb-studio/node_modules/playwright-core/index.mjs', import.meta.url).href
);
const [port, variant, launches, heat, sw] = process.argv.slice(2);
const dir = await mkdtemp(join(process.env.BENCH_TMP, 's3-probe-'));
const url = `http://127.0.0.1:${port}/bench/page.html?v=${variant}&heat=${heat}${sw ? '&sw=1' : ''}`;

async function bytes(path) {
  try {
    let total = 0;
    for (const entry of await readdir(path, { recursive: true, withFileTypes: true }))
      if (entry.isFile()) total += (await stat(join(entry.parentPath, entry.name))).size;
    return total;
  } catch {
    return 0;
  }
}

try {
  for (let launch = 1; launch <= Number(launches); launch++) {
    const context = await chromium.launchPersistentContext(dir, {
      executablePath: process.env.CHROMIUM_PATH,
      headless: true,
      args: (process.env.CHROMIUM_ARGS ?? '').split(' ').filter(Boolean),
    });
    const page = context.pages()[0] ?? (await context.newPage());
    if (sw && launch === 1) {
      await page.goto(`${url}&phase=install`);
      await page.waitForFunction(() => window.__result, null, { timeout: 60000 });
    }
    await page.goto(url);
    await page.waitForFunction(() => window.__result, null, { timeout: 180000 });
    const r = await page.evaluate(() => window.__result);
    await page.waitForTimeout(Number(process.env.LINGER_MS ?? 8000));
    await context.close();
    const codeCache = await bytes(join(dir, 'Default', 'Code Cache', 'wasm'));
    const jsCache = await bytes(join(dir, 'Default', 'Code Cache', 'js'));
    console.log(
      JSON.stringify({ launch, variant, sw: Boolean(sw), compileMs: r.compileMs, firstCallMs: r.firstCallMs, delivery: r.deliveryType, wasmCodeCacheAfter: codeCache, jsCodeCacheAfter: jsCache }),
    );
  }
} finally {
  await rm(dir, { recursive: true, force: true });
}
