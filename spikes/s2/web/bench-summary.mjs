// SPDX-License-Identifier: AGPL-3.0-or-later
// Summarises repeated bench runs: for each CPU rate, engine and draw mode, the range over runs
// of each metric's median and p95, and the load average around the runs.
//   node bench-summary.mjs <tag prefix>     reads ../data/<prefix>*.json
import { readdirSync, readFileSync } from 'node:fs';

const prefix = process.argv[2] ?? 'bench-r3-';
const dir = new URL('../data/', import.meta.url);
const rows = readdirSync(dir)
  .filter((f) => f.startsWith(prefix) && f.endsWith('.json'))
  .flatMap((f) => JSON.parse(readFileSync(new URL(f, dir), 'utf8')).results);
const metrics = [
  'layout200', 'layout200warm', 'draw200', 'layoutDraw200ToPaint', 'keyLayout', 'keyDraw', 'keyToPaint',
  'switchLayout200', 'switchToPaint', 'visibleToPaint', 'instantiateAndFonts', 'htmlCold200ToPaint', 'htmlKeyToPaint',
];
const groups = new Map();
for (const r of rows) {
  const k = `x${r.rate} ${r.engine}${r.engine === 'html' ? '' : `:${r.drawMode}`}`;
  if (!groups.has(k)) groups.set(k, []);
  groups.get(k).push(r);
}
const range = (v) => {
  const s = [...v].sort((a, b) => a - b);
  const m = s[Math.floor(s.length / 2)];
  return `${m.toFixed(1)} [${s[0].toFixed(1)}-${s[s.length - 1].toFixed(1)}]`;
};
const loads = rows.flatMap((r) => [r.loadBefore, r.loadAfter]).map((l) => Number(String(l).split(' ')[0]));
console.log(`${rows.length} runs; 1-minute load average ${Math.min(...loads)} to ${Math.max(...loads)}`);
console.log('value: median of the runs [lowest-highest run], for the per-run median and the per-run p95');
for (const [k, rs] of [...groups].sort()) {
  console.log(`\n${k} (${rs.length} runs${rs[0].visibleFrames ? `, ${rs[0].visibleFrames} frames in view` : ''})`);
  for (const m of metrics) {
    const have = rs.filter((r) => r[m]);
    if (!have.length) continue;
    console.log(`  ${m.padEnd(22)} median ${range(have.map((r) => r[m].median)).padEnd(22)} p95 ${range(have.map((r) => r[m].p95))}`);
  }
}
