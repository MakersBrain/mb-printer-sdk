// SPDX-License-Identifier: AGPL-3.0-or-later
// Runs run.mjs's bench on a real Chrome reached over CDP (an Android phone through adb), for S2's phone gate.
//   adb forward tcp:9222 localabstract:chrome_devtools_remote
//   adb reverse tcp:47322 tcp:47322
//   S2_CDP=http://127.0.0.1:9222 S2_TAG=phone-1 node run-phone.mjs 1 2 4
// The page loads from http://localhost:<port> on the phone, through adb reverse, so it is a secure context.
// The viewport is set to run.mjs's 1600 x 1200 at scale 1 with Emulation.setDeviceMetricsOverride, so the frames in
// view match the desktop runs. Each rate and engine gets a fresh tab, as run.mjs gives each a fresh context.
import { chromium } from 'playwright-core';
import { writeFileSync } from 'node:fs';
import { serve } from './server.mjs';

const port = Number(process.env.S2_PORT ?? 47322);
const rates = process.argv.slice(2).length ? process.argv.slice(2).map(Number) : [1, 2, 4];
const engines = (process.env.S2_ENGINES ?? 'parley:svgpiece,parley-o3:svgpiece,html').split(',');
const server = await serve(port);
const browser = await chromium.connectOverCDP(process.env.S2_CDP);
const context = browser.contexts()[0];
const f = (r, k) => (r[k] ? `${r[k].median.toFixed(1)}/${r[k].p95.toFixed(1)}` : '-');
const results = [];

async function page(rate) {
  const p = await context.newPage();
  p.on('console', (m) => process.stderr.write(`[page] ${m.text()}\n`));
  p.on('pageerror', (e) => process.stderr.write(`[page error] ${e}\n`));
  const cdp = await context.newCDPSession(p);
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1600, height: 1200, deviceScaleFactor: 1, mobile: false });
  await p.goto(`http://localhost:${port}/web/index.html`);
  await p.waitForFunction(() => window.s2 && window.s2c, null, { timeout: 120000 });
  await cdp.send('Emulation.setCPUThrottlingRate', { rate });
  const ua = await p.evaluate(() => navigator.userAgent);
  return { p, cdp, ua };
}

try {
  for (const rate of rates) {
    for (const spec of engines) {
      const [engine, drawMode = 'svg'] = spec.split(':');
      const { p, cdp, ua } = await page(rate);
      const started = new Date().toISOString();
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
      const row = { rate, engine, drawMode, started, finished: new Date().toISOString(), userAgent: ua, ...r };
      results.push(row);
      console.log(
        `x${rate} ${spec.padEnd(18)} cold200 ${f(r, 'layout200')} warm200 ${f(r, 'layout200warm')} draw200 ${f(r, 'draw200')} cold->paint ${f(r, 'layoutDraw200ToPaint')} | key ${f(r, 'keyLayout')} draw ${f(r, 'keyDraw')} ->paint ${f(r, 'keyToPaint')} | switch ${f(r, 'switchLayout200')} ->paint ${f(r, 'switchToPaint')} | view(${r.visibleFrames ?? '-'}) ->paint ${f(r, 'visibleToPaint')} | html ${f(r, 'htmlCold200ToPaint')} key ${f(r, 'htmlKeyToPaint')} | inst ${f(r, 'instantiateAndFonts')}`,
      );
      await cdp.send('Emulation.setCPUThrottlingRate', { rate: 1 }).catch(() => {});
      await p.close();
    }
  }
  const tag = process.env.S2_TAG ?? 'phone';
  writeFileSync(`../data/${tag}.json`, JSON.stringify({ browser: browser.version(), results }, null, 1));
} finally {
  await browser.close().catch(() => {});
  server.close();
}
