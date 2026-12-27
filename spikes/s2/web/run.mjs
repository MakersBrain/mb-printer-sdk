// SPDX-License-Identifier: AGPL-3.0-or-later
// Drives headless Chromium (the web profile's) for spike S2.
//   node run.mjs lines [set...]     Chromium's own breaks for the fixtures and the stress set
//   node run.mjs drift              piece drift when the browser shapes engine lines itself
//   node run.mjs bench <rate...>    timings for every engine at each CPU throttling rate
// Writes JSON to ../data/. Port: S2_PORT or 47322.
import { chromium } from 'playwright-core';
import { writeFileSync } from 'node:fs';
import { readFileSync } from 'node:fs';
import { serve } from './server.mjs';

const port = Number(process.env.S2_PORT ?? 47322);
const base = `http://127.0.0.1:${port}`;
const [mode, ...rest] = process.argv.slice(2);
const server = await serve(port);
const browser = await chromium.launch({
  executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH,
  args: ['--disable-gpu-vsync', '--disable-frame-rate-limit'].filter(() => process.env.S2_UNCAPPED === '1'),
});
const load = () => readFileSync('/proc/loadavg', 'utf8').split(' ').slice(0, 3).join(' ');

async function page(rate = 1) {
  const context = await browser.newContext({ viewport: { width: 1600, height: 1200 }, deviceScaleFactor: 1 });
  const p = await context.newPage();
  p.on('console', (m) => process.stderr.write(`[page] ${m.text()}\n`));
  p.on('pageerror', (e) => process.stderr.write(`[page error] ${e}\n`));
  await p.goto(`${base}/web/index.html`);
  await p.waitForFunction(() => window.s2 && window.s2c);
  const cdp = await context.newCDPSession(p);
  await cdp.send('Emulation.setCPUThrottlingRate', { rate });
  return { p, context };
}

try {
  if (mode === 'lines') {
    const { p, context } = await page();
    await p.evaluate(() => window.s2c.setup());
    for (const set of rest.length ? rest : ['fixtures', 'stress', '200']) {
      for (const flex of [false, true]) {
        const lines = await p.evaluate(([f, x]) => window.s2c.browserLines(f, x), [`frames-${set}.json`, flex]);
        writeFileSync(`../data/lines-chrome${flex ? '-flexruns' : ''}-${set}.json`, JSON.stringify(lines));
      }
    }
    await context.close();
    console.log('chromium', browser.version());
  } else if (mode === 'drift') {
    const { p, context } = await page();
    await p.evaluate(() => window.s2c.setup());
    const out = {};
    for (const engine of ['parley', 'rb', 'cosmic'])
      for (const set of ['fixtures', 'stress', '200', 'keystroke'])
        for (const zoom of [1, 4])
          out[`${engine}/${set}/${zoom * 100}%`] = await p.evaluate(([e, f, z]) => window.s2c.drift(`/wasm/${e}.wasm`, f, z), [engine, `frames-${set}.json`, zoom]);
    writeFileSync('../data/drift.json', JSON.stringify(out, null, 1));
    console.log(JSON.stringify(out, null, 1));
    await context.close();
  } else if (mode === 'bench') {
    // S2_ENGINES: comma list of engine[:drawmode]; html is today's CSS path.
    const rates = rest.length ? rest.map(Number) : [1, 4, 6];
    const engines = (process.env.S2_ENGINES ?? 'rb:svg,parley:svg,cosmic:svg,parley:canvas,html').split(',');
    const results = [];
    const f = (r, k) => (r[k] ? `${r[k].median.toFixed(1)}/${r[k].p95.toFixed(1)}` : '-');
    for (const rate of rates) {
      for (const spec of engines) {
        const [engine, drawMode = 'svg'] = spec.split(':');
        const { p, context } = await page(rate);
        const before = load();
        let r;
        if (engine === 'html') {
          await p.evaluate(() => window.s2c.setup());
          r = await p.evaluate(() => window.s2c.htmlTimings(20));
        } else {
          const setup = await p.evaluate(([u, m]) => window.s2.setup(u, m), [`/wasm/${engine}.wasm`, drawMode]);
          const cold = await p.evaluate(() => window.s2.cold(20));
          const warm = await p.evaluate(() => window.s2.warm(20));
          const keys = await p.evaluate(() => window.s2.keystrokes(2));
          const sw = await p.evaluate(() => window.s2.recordSwitch(20));
          const vis = await p.evaluate(() => window.s2.visibleFirst(20));
          r = { ...setup, ...cold, ...warm, ...keys, ...sw, ...vis };
        }
        const row = { rate, engine, drawMode, loadBefore: before, loadAfter: load(), ...r };
        results.push(row);
        console.log(
          `x${rate} ${spec.padEnd(14)} cold200 ${f(r, 'layout200')} warm200 ${f(r, 'layout200warm')} draw200 ${f(r, 'draw200')} cold->paint ${f(r, 'layoutDraw200ToPaint')} | key ${f(r, 'keyLayout')} draw ${f(r, 'keyDraw')} ->paint ${f(r, 'keyToPaint')} | switch ${f(r, 'switchLayout200')} ->paint ${f(r, 'switchToPaint')} | view(${r.visibleFrames ?? '-'}) ->paint ${f(r, 'visibleToPaint')} | html ${f(r, 'htmlCold200ToPaint')} key ${f(r, 'htmlKeyToPaint')} | inst ${f(r, 'instantiateAndFonts')} | load ${before} -> ${row.loadAfter}`,
        );
        await context.close();
      }
    }
    const tag = process.env.S2_TAG ?? 'bench';
    writeFileSync(`../data/${tag}.json`, JSON.stringify({ chromium: browser.version(), results }, null, 1));
  }
} finally {
  await browser.close();
  server.close();
}
