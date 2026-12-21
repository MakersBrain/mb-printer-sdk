// SPDX-License-Identifier: AGPL-3.0-or-later
// Places frames on one page for the three-output check (canvas, PDF, thermal raster):
// data/demo-stress.json (the stress set in two columns) and data/demo-leaflet.json (the leaflet
// fixture's body page). Heights come from the rb engine's layout in data/lines-rb-*.json.
import { readFileSync, writeFileSync } from 'node:fs';

const dir = new URL('../data/', import.meta.url);
const read = (f) => JSON.parse(readFileSync(new URL(f, dir), 'utf8'));

const stress = read('frames-stress.json');
const heights = read('lines-rb-stress.json').map((l) => l.height);
const col = [5000, 5000];
const placed = stress.map((f, i) => {
  const c = col[0] <= col[1] ? 0 : 1;
  const x = c === 0 ? 5000 : 75000;
  const y = col[c];
  col[c] += Math.ceil(heights[i]) + 6000;
  return { ...f, page: 0, x, y, height: Math.ceil(heights[i]) + 2000 };
});
const pageHeight = Math.max(...col) + 5000;
for (const f of placed) Object.assign(f, { pageWidth: 140000, pageHeight });
writeFileSync(new URL('demo-stress.json', dir), JSON.stringify(placed));

const leaflet = read('frames-fixtures.json').filter((f) => f.name.startsWith('leaflet') && f.page === 1).map((f) => ({ ...f, page: 0 }));
writeFileSync(new URL('demo-leaflet.json', dir), JSON.stringify(leaflet));
console.log(`stress page 140 x ${pageHeight / 1000} mm, ${placed.length} frames; leaflet ${leaflet.length} frames`);
