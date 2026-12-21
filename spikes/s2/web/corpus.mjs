// SPDX-License-Identifier: AGPL-3.0-or-later
// Builds the spike's inputs from the v6 draft fixtures: frames-fixtures.json (the four
// fixtures' text frames), frames-stress.json, frames-200.json (a 200-frame document) and
// frames-keystroke.json (one body frame typed into, 30 states).
// Usage: node corpus.mjs <mb-studio/docs/v6-schema/fixtures> <out dir>
import { readFileSync, writeFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';

const [fixturesDir, outDir] = process.argv.slice(2);

// Every face maps to a registered DejaVu Sans: index 0 regular, 1 bold. The thermal label's
// bitmap-8x8 face is laid out in DejaVu here (see the record).
function frameFromFixture(doc, page, pageIndex, frame) {
  const story = doc.stories.find((s) => s.id === frame.story);
  const fontIndex = () => 0;
  const style = (s) => {
    const out = {};
    if (s.font) out.font = fontIndex(s.font);
    if (s.size) out.size = s.size;
    if (s.italic !== undefined) out.italic = s.italic;
    if (s.underline !== undefined) out.underline = s.underline;
    if (s.letterSpacing !== undefined) out.letterSpacing = s.letterSpacing;
    if (s.align) out.align = s.align;
    if (s.lineHeight) out.lineHeight = s.lineHeight;
    return out;
  };
  const inset = frame.inset ?? 0;
  return {
    name: `${doc.name ?? 'doc'}:${frame.id}`,
    page: pageIndex,
    x: frame.transform.x + inset,
    y: frame.transform.y + inset,
    pageWidth: page.size.width,
    pageHeight: page.size.height,
    width: frame.transform.width - 2 * inset,
    height: frame.transform.height - 2 * inset,
    overflow: frame.overflow,
    defaults: style(story.defaults),
    text: story.text,
    runs: (story.runs ?? []).map((r) => ({ text: r.text, ...style(r) })),
    paragraphs: (story.paragraphs ?? []).map(style),
  };
}

const fixtures = [];
for (const file of readdirSync(fixturesDir).filter((f) => f.endsWith('.json')).sort()) {
  const doc = JSON.parse(readFileSync(join(fixturesDir, file), 'utf8'));
  doc.name = file.replace('.json', '');
  doc.pages.forEach((page, pi) => {
    for (const el of page.elements) if (el.type === 'text') fixtures.push(frameFromFixture(doc, page, pi, el));
  });
}

const sh = '\u00AD';
const nb = '\u00A0';
const nnb = '\u202F';
const plain = (name, text, width, extra = {}) => ({
  name,
  width,
  height: 80000,
  overflow: 'word-wrap',
  defaults: { font: 0, size: 4200, align: 'left', lineHeight: 1200, ...(extra.defaults ?? {}) },
  text,
  runs: extra.runs ?? [],
  paragraphs: extra.paragraphs ?? [],
});
const stress = [
  plain('long-words', 'Supercalifragilisticexpialidocious and Rindfleischetikettierungsüberwachungsaufgabenübertragungsgesetz end', 30000),
  plain('hyphens', 'A state-of-the-art, well-known, up-to-date e-mail workflow for twenty-five makers', 40000),
  plain('soft-hyphens', `Inter${sh}natio${sh}nali${sh}sa${sh}tion de la commu${sh}ni${sh}ca${sh}tion et Silben${sh}trennung`, 35000),
  plain('french', `«${nb}Ça coûte 12,50${nb}€${nb}»${nb}: l’œuvre d’un cœur naïf, déjà vue à l’Hôtel-Dieu${nnb}; où êtes-vous${nnb}? Où est l’âme${nb}?`, 45000),
  plain('ligatures', 'office affluent fjord fluffy efficient waffle shuffle firefly', 40000),
  {
    ...plain('runs-mid-word', '', 30000),
    text: 'Handmade ceramics from Lyon workshop',
    runs: [
      { text: 'Hand' },
      { text: 'made', font: 1 },
      { text: ' ceramics ' },
      { text: 'from', italic: true },
      { text: ' Lyon' },
      { text: ' workshop', size: 6000 },
    ],
  },
  plain('url', 'See https://makersbrain.example/studio/templates/price-tags?lang=fr for more', 40000),
  plain('nbsp-numbers', `Total 12${nnb}345,67${nb}€ TTC — 1${nnb}000 étiquettes imprimées`, 30000),
  plain('spaces', 'two  spaces   three    four     five      six', 25000),
  plain('letter-spacing', 'SPACED CAPITALS FOR A HEADING', 50000, { defaults: { size: 5000, letterSpacing: 800 } }),
  plain('justify', 'Centre, open and pull your first cylinders. Clay, glazes and firing are included. Bring clothes that can get muddy.', 60000, { defaults: { align: 'justify', lineHeight: 1400 } }),
  plain('empty-paragraphs', 'Line one\n\nLine three after an empty one', 40000),
  plain('centre-right', 'Centred text over\nseveral short lines', 30000, { defaults: { align: 'center' }, paragraphs: [{}, { align: 'right' }] }),
];

// A deterministic 200-frame document: labels, subtitles and body copy, mixed runs.
let seed = 42;
const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
const pick = (a) => a[Math.floor(rnd() * a.length)];
const words = (
  'atelier céramique grès émail cuisson tournage poterie mug bol assiette vase théière tasse ' +
  'stoneware glaze firing wheel throwing kiln studio workshop handmade speckled matte glossy ' +
  'well-known state-of-the-art naïve déjà cœur œuvre façade fiancé élève Noël piñata ' +
  'office efficient fluffy affluent the and of with for from at in a to by on our your ' +
  'price label shipping inventory record template batch sheet printer thermal leaflet ' +
  'Saturday April morning beginners clay included clothes muddy cylinders centre open pull'
).split(' ');
const sentence = (n) => {
  const out = [];
  for (let i = 0; i < n; i++) out.push(pick(words));
  let s = out.join(' ');
  s = s[0].toUpperCase() + s.slice(1);
  return s;
};
function bodyRuns(text) {
  // Split into 3-6 runs at word boundaries with bold, italic, size and spacing changes.
  const parts = text.split(' ');
  const cuts = new Set();
  const n = 3 + Math.floor(rnd() * 4);
  while (cuts.size < n - 1) cuts.add(1 + Math.floor(rnd() * (parts.length - 1)));
  const sorted = [...cuts].sort((a, b) => a - b);
  const runs = [];
  let at = 0;
  for (const [i, c] of [...sorted, parts.length].entries()) {
    const piece = parts.slice(at, c).join(' ') + (c < parts.length ? ' ' : '');
    at = c;
    const run = { text: piece };
    const kind = i % 4;
    if (kind === 1) run.font = 1;
    if (kind === 2) run.italic = true;
    if (kind === 3 && rnd() < 0.5) run.size = 5200;
    if (kind === 3 && rnd() >= 0.5) run.letterSpacing = 300;
    runs.push(run);
  }
  return runs;
}
const doc200 = [];
for (let i = 0; i < 200; i++) {
  const kind = i % 10;
  if (kind < 4) {
    doc200.push({
      name: `label-${i}`,
      width: 20000 + Math.floor(rnd() * 40000),
      height: 8000 + Math.floor(rnd() * 8000),
      overflow: pick(['shrink-to-fit', 'no-wrap', 'shrink-to-fit']),
      defaults: { font: pick([0, 1]), size: 3000 + Math.floor(rnd() * 6000), align: pick(['left', 'center', 'right']), lineHeight: 1100 },
      text: sentence(1 + Math.floor(rnd() * 4)),
      runs: [],
      paragraphs: [],
    });
  } else if (kind < 7) {
    doc200.push({
      name: `sub-${i}`,
      width: 30000 + Math.floor(rnd() * 50000),
      height: 30000,
      overflow: 'word-wrap',
      defaults: { font: 0, size: 3000 + Math.floor(rnd() * 2000), align: pick(['left', 'center']), lineHeight: 1300 },
      text: sentence(5 + Math.floor(rnd() * 10)),
      runs: [],
      paragraphs: [],
    });
  } else {
    const text = sentence(40 + Math.floor(rnd() * 50)) + '.';
    doc200.push({
      name: `body-${i}`,
      width: 60000 + Math.floor(rnd() * 70000),
      height: 150000,
      overflow: 'word-wrap',
      defaults: { font: 0, size: 2800 + Math.floor(rnd() * 1400), align: pick(['left', 'justify']), lineHeight: 1400 },
      text,
      runs: bodyRuns(text),
      paragraphs: [],
    });
  }
}
for (const f of doc200) if (f.runs.length && f.runs.map((r) => r.text).join('') !== f.text) throw new Error(f.name);

// The keystroke case: a long body frame with runs, typed into one character at a time.
const base = {
  name: 'keystroke',
  width: 110000,
  height: 150000,
  overflow: 'word-wrap',
  defaults: { font: 0, size: 3500, align: 'justify', lineHeight: 1400 },
  text: '',
  runs: [],
  paragraphs: [],
};
const body = sentence(95) + '.';
const typed = ' Added words typed at the end of the copy.';
const bodyR = bodyRuns(body);
const keystroke = [];
for (let k = 0; k < 30; k++) {
  const text = body + typed.slice(0, k + 1);
  const runs = bodyR.map((r) => ({ ...r }));
  runs[runs.length - 1] = { ...runs[runs.length - 1], text: runs[runs.length - 1].text + typed.slice(0, k + 1) };
  keystroke.push({ ...base, text, runs });
}
const write = (name, data) => writeFileSync(join(outDir, name), JSON.stringify(data, null, 0));
write('frames-fixtures.json', fixtures);
write('frames-stress.json', stress);
write('frames-200.json', doc200);
write('frames-keystroke.json', keystroke);
const chars = doc200.reduce((s, f) => s + [...f.text].length, 0);
console.log(`fixtures ${fixtures.length}, stress ${stress.length}, doc200 ${doc200.length} frames / ${chars} chars, keystroke ${[...keystroke[0].text].length} chars`);
