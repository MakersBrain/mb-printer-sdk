// SPDX-License-Identifier: AGPL-3.0-or-later
// Compares line breaks between sources: the three engines, Chromium (today's canvas) and the
// SDK v5 emulation at 203 and 300 dpi. A frame agrees when every paragraph wraps at the same
// characters. Usage: node compare-lines.mjs [wrapping | show <set>]; `wrapping` counts only the
// frames that wrap (word-wrap, auto-height): no-wrap and shrink-to-fit frames agree trivially.
import { readFileSync, existsSync } from 'node:fs';

const dir = new URL('../data/', import.meta.url);
const read = (f) => JSON.parse(readFileSync(new URL(f, dir), 'utf8'));
const sources = ['rb', 'parley', 'parley-shy', 'cosmic', 'chrome', 'chrome-flexruns', 'sdk5-203', 'sdk5-300'];
// shygrid: the soft-hyphen frames at 28 to 42 mm (web/shy-corpus.mjs), when built.
const sets = ['fixtures', 'stress', '200', 'keystroke', 'shygrid'].filter((s) => existsSync(new URL(`frames-${s}.json`, dir)));

function load(source, set) {
  const f = `lines-${source}-${set}.json`;
  if (!existsSync(new URL(f, dir))) return undefined;
  const data = read(f);
  return data.map((x) => (Array.isArray(x) ? x : x.lines));
}

/** Soft breaks: line starts that are not paragraph starts, as character offsets. */
function softBreaks(frame, lines) {
  const chars = [...frame.text];
  const paraStarts = new Set([0]);
  chars.forEach((c, i) => c === '\n' && paraStarts.add(i + 1));
  return lines
    .map(([s]) => s)
    .filter((s) => !paraStarts.has(s))
    // A line that starts with the spaces of a wrap starts at the word after them.
    .map((s) => {
      while (chars[s] === ' ') s++;
      return s;
    })
    .join(',');
}

const [cmd, which] = process.argv.slice(2);
if (cmd === 'show') {
  const frames = read(`frames-${which}.json`);
  const all = Object.fromEntries(sources.map((s) => [s, load(s, which)]).filter(([, v]) => v));
  frames.forEach((f, i) => {
    console.log(`===== ${f.name ?? i} (${f.width / 1000} mm, ${f.overflow})`);
    const chars = [...f.text];
    for (const [s, lines] of Object.entries(all))
      console.log(`  ${s.padEnd(16)} ${lines[i].map(([a, b]) => chars.slice(a, b).join('').replace(/\u00AD/g, '~').replace(/\n/g, '/')).join(' | ')}`);
  });
} else if (!cmd || cmd === 'wrapping') {
  const wraps = (f) => f.overflow === 'word-wrap' || f.overflow === 'auto-height';
  for (const set of sets) {
    const every = read(`frames-${set}.json`);
    const keep = every.map((f) => cmd !== 'wrapping' || wraps(f));
    const frames = every.filter((_, i) => keep[i]);
    const all = Object.fromEntries(
      sources.map((s) => [s, load(s, set)?.filter((_, i) => keep[i])]).filter(([, v]) => v),
    );
    const keys = Object.keys(all);
    console.log(`\n${set}: ${frames.length} frames, ${frames.filter(wraps).length} wrapping`);
    console.log(`${''.padEnd(16)}${keys.map((k) => k.padStart(16)).join('')}`);
    for (const a of keys) {
      const row = keys.map((b) => {
        let same = 0;
        frames.forEach((f, i) => {
          if (softBreaks(f, all[a][i]) === softBreaks(f, all[b][i])) same++;
        });
        return `${same}/${frames.length}`.padStart(16);
      });
      console.log(`${a.padEnd(16)}${row.join('')}`);
    }
  }
}

// node compare-lines.mjs diff <set> <a> <b>: the first differing line of each frame that differs.
if (cmd === 'diff') {
  const [, set, a, b] = process.argv.slice(2);
  const frames = read(`frames-${set}.json`);
  const A = load(a, set), B = load(b, set);
  frames.forEach((f, i) => {
    if (softBreaks(f, A[i]) === softBreaks(f, B[i])) return;
    const chars = [...f.text];
    const la = A[i].map(([s, e]) => chars.slice(s, e).join('').trimEnd());
    const lb = B[i].map(([s, e]) => chars.slice(s, e).join('').trimEnd());
    const k = la.findIndex((l, j) => l !== lb[j]);
    console.log(`${f.name} (${f.width / 1000} mm): ${a} "${la[k]}" | ${b} "${lb[k]}"`);
  });
}
