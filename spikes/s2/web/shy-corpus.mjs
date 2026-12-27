// SPDX-License-Identifier: AGPL-3.0-or-later
// Builds data/frames-shy.json: text with soft hyphens for the soft-hyphen check
// (`s2-outputs shy`). Deterministic. Hyphenation points are set by hand ("~" below becomes
// U+00AD); they need not be dictionary-perfect, only many and varied. The check re-lays every
// frame at box widths of 28 to 42 mm and in all four alignments, so the widths here are nominal.
//   French and English body text, 3 to 6 runs (bold, italic, size, letter spacing), some runs
//   cut inside a word at a soft hyphen; and edge cases: a soft hyphen before a space, at a
//   paragraph's end, at the text's start, two in a row, between letters that form a ligature
//   (of~fice), next to a style change, with letter spacing, in a word longer than the box.
// Also writes data/frames-shygrid.json (every frame at 28 to 42 mm by 1 mm).
// Usage: node shy-corpus.mjs ../data
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';

const [outDir = '../data'] = process.argv.slice(2);
const sh = (s) => s.replace(/~/g, '\u00AD');

const french = (
  'in~ter~na~tio~nal com~mu~ni~ca~tion cé~ra~mique tour~nage po~te~rie cuis~son émail~lage ' +
  'ate~lier tra~di~tion~nel ar~ti~sa~nal mo~de~lage dé~co~ra~tion ex~po~si~tion pro~fes~sion~nel ' +
  'ap~pren~tis~sage in~for~ma~tion ré~ser~va~tion im~pri~mante éti~quette fa~bri~ca~tion ' +
  'en~tre~prise mar~chan~dise dis~po~nible ex~cep~tion~nel par~ti~cu~liè~re~ment re~mar~quable ' +
  'sou~ve~nir fa~çade œu~vre dé~jà fian~cé élève naïve théière as~siette ef~fi~cace souf~fler ' +
  'of~fi~ciel af~fluence gref~fer bouf~fée ma~gni~fique ins~crip~tion pa~tri~moine ' +
  'de la le et un une des pour avec dans sur nos vos à en du au les'
).split(' ');
const english = (
  'in~ter~na~tion~al com~mu~ni~ca~tion ce~ram~ics work~shop stone~ware pot~tery fir~ing ' +
  'throw~ing hand~made speck~led in~for~ma~tion reser~va~tion print~er in~ven~to~ry tem~plate ' +
  'ship~ping beau~ti~ful~ly ex~cep~tion~al par~tic~u~lar~ly re~mark~able un~for~get~table ' +
  'pro~fes~sion~al ap~pren~tice~ship dec~o~ra~tion ex~hi~bi~tion man~u~fac~tur~ing mer~chan~dise ' +
  'avail~able ef~fi~cient of~fi~cial af~flu~ent waf~fle shuf~fle fluff~i~est Sat~ur~day ' +
  'be~gin~ners cyl~in~ders tem~per~a~ture ac~com~mo~da~tion ' +
  'the and of with for from at in a to by on our your'
).split(' ');

let seed = 7;
const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
const pick = (a) => a[Math.floor(rnd() * a.length)];
const sentence = (list, n) => {
  const out = [];
  for (let i = 0; i < n; i++) out.push(pick(list));
  const s = out.join(' ');
  return s[0].toUpperCase() + s.slice(1);
};

/** 3 to 6 runs; a cut lands at a word boundary, or inside a word just before or after a soft hyphen. */
function runs(text) {
  const chars = [...text];
  const cuts = new Set();
  const n = 3 + Math.floor(rnd() * 4);
  for (let tries = 0; cuts.size < n - 1 && tries < 1000; tries++) {
    const at = 1 + Math.floor(rnd() * (chars.length - 1));
    const c = chars[at - 1];
    if (c === ' ' || c === '\u00AD' || chars[at] === '\u00AD') cuts.add(at);
  }
  const sorted = [...cuts].sort((a, b) => a - b);
  const out = [];
  let at = 0;
  for (const [i, c] of [...sorted, chars.length].entries()) {
    const run = { text: chars.slice(at, c).join('') };
    at = c;
    const kind = i % 4;
    if (kind === 1) run.font = 1;
    if (kind === 2) run.italic = true;
    if (kind === 3 && rnd() < 0.5) run.size = 5200;
    if (kind === 3 && run.size === undefined) run.letterSpacing = 300;
    out.push(run);
  }
  return out;
}

const frame = (name, text, extra = {}) => ({
  name,
  width: 35000,
  height: 200000,
  overflow: 'word-wrap',
  defaults: { font: 0, size: 4200, align: 'left', lineHeight: 1200, ...(extra.defaults ?? {}) },
  text,
  runs: extra.runs ?? [],
  paragraphs: [],
});

const frames = [];
for (let i = 0; i < 12; i++) {
  const text = sh(sentence(french, 25 + Math.floor(rnd() * 30)) + '.');
  const size = 3000 + Math.floor(rnd() * 2200);
  frames.push(frame(`fr-${i}`, text, { defaults: { size }, runs: i % 3 === 0 ? [] : runs(text) }));
}
for (let i = 0; i < 12; i++) {
  const text = sh(sentence(english, 25 + Math.floor(rnd() * 30)) + '.');
  const size = 3000 + Math.floor(rnd() * 2200);
  frames.push(frame(`en-${i}`, text, { defaults: { size }, runs: i % 3 === 0 ? [] : runs(text) }));
}
// Two paragraphs, the first ending in a soft hyphen (no break there: draws nothing).
frames.push(frame('para-end', sh('La com~mu~ni~ca~tion in~ter~na~tio~nale des ate~liers~\nSe~cond pa~ra~graphe, com~mu~ni~ca~tion~')));
frames.push(frame('before-space', sh('Ein~ trag com~ mu~ni~ca~tion~ and in~ter~ na~tion~al~ work~ shop~ re~ser~ va~tion')));
frames.push(frame('start-and-double', sh('~start in~~ter~~na~~tion~~al com~~mu~~ni~~ca~~tion ap~~pren~~tice~~ship')));
frames.push(frame('ligatures', sh('of~fice of~fi~cial ef~fi~cient af~flu~ent waf~fle shuf~fle souf~fler ef~fi~cace of~fi~ciel fluff~i~est')));
{
  const text = sh('Inter~national com~munication pro~fessional ap~prenticeship ex~ceptional');
  frames.push(
    frame('style-at-shy', text, {
      runs: [
        { text: sh('Inter~'), font: 1 },
        { text: sh('national com') },
        { text: sh('~munication pro~'), italic: true },
        { text: sh('fessional ap'), size: 5200 },
        { text: sh('~prenticeship ex~ceptional'), font: 1, letterSpacing: 400 },
      ],
    }),
  );
}
frames.push(frame('letter-spacing', sh('IN~TER~NA~TIO~NAL COM~MU~NI~CA~TION EX~PO~SI~TION'), { defaults: { size: 4000, letterSpacing: 800 } }));
frames.push(
  frame('long-word', sh('Rind~fleisch~eti~ket~tie~rungs~über~wa~chungs~auf~ga~ben~über~tra~gungs~ge~setz and su~per~cal~i~frag~il~is~tic~ex~pi~al~i~do~cious')),
);
frames.push(frame('big', sh('Ex~po~si~tion in~ter~na~tio~nale de cé~ra~mique'), { defaults: { size: 7000 } }));

writeFileSync(join(outDir, 'frames-shy.json'), JSON.stringify(frames));
// The same frames at 28 to 42 mm by 1 mm, left aligned, for line breaks against Chromium
// (`node run.mjs lines shygrid`, `node compare-lines.mjs wrapping`).
const grid = [];
for (const f of frames)
  for (let mm = 28; mm <= 42; mm++) grid.push({ ...f, name: `${f.name}@${mm}`, width: mm * 1000 });
writeFileSync(join(outDir, 'frames-shygrid.json'), JSON.stringify(grid));
const shys = frames.reduce((s, f) => s + [...f.text].filter((c) => c === '\u00AD').length, 0);
console.log(`frames-shy.json: ${frames.length} frames, ${shys} soft hyphens`);
