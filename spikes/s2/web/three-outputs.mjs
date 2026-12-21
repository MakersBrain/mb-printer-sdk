// SPDX-License-Identifier: AGPL-3.0-or-later
// The three-output check. For a demo page laid out once by an engine:
//   node three-outputs.mjs canvas <engine> <demo> [piece|exact]   screenshot of the SVG canvas at 203 dpi
//   node three-outputs.mjs compare <engine> <demo> [piece|exact]  pixel agreement of canvas, PDF and thermal
//                                                   rasters, an overlay PNG, and the PDF's text
//                                                   lines (pdftotext -bbox-layout) against the
//                                                   engine's lines
// Inputs come from ../out (written by the s2-outputs binary and by mutool / pdftotext).
import { readFileSync, writeFileSync } from 'node:fs';
import { inflateSync, deflateSync } from 'node:zlib';

// mode: piece (default; one <text> per line piece at the engine's first x, the recommended
// drawing) or exact (every character at the engine's x).
const [cmd, engine, demo, mode = 'piece'] = process.argv.slice(2);
const out = (f) => new URL(`../out/${f}`, import.meta.url);
const data = (f) => new URL(`../data/${f}`, import.meta.url);
const DPI = 203;

if (cmd === 'canvas') {
  const { chromium } = await import('playwright-core');
  const { serve } = await import('./server.mjs');
  const port = Number(process.env.S2_PORT ?? 47324);
  const server = await serve(port);
  const browser = await chromium.launch({ executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH });
  const context = await browser.newContext({ deviceScaleFactor: DPI / 96, viewport: { width: 1200, height: 1000 } });
  const page = await context.newPage();
  await page.goto(`http://127.0.0.1:${port}/web/index.html`);
  await page.waitForFunction(() => window.s2c);
  await page.evaluate(
    async ([engine, demo, mode]) => {
      const m = await import('/web/engine.js');
      const fonts = await m.fontBytes();
      await m.registerBrowserFonts(fonts);
      const e = await m.WasmEngine.instantiate(await m.WasmEngine.compile(`/wasm/${engine}.wasm`), fonts);
      const frames = await (await fetch(`/data/demo-${demo}.json`)).json();
      const laid = e.layout(frames);
      const pw = frames[0].pageWidth / 1000, ph = frames[0].pageHeight / 1000;
      document.body.innerHTML = `<svg id="page" viewBox="0 0 ${pw} ${ph}" font-family="${m.FAMILY}" style="display:block;background:#fff;width:${pw * m.PX_PER_MM}px;height:${ph * m.PX_PER_MM}px">${frames
        .map((f, i) => `<g transform="translate(${f.x / 1000} ${f.y / 1000})">${m.frameSvg(f, laid[i], mode === 'piece')}</g>`)
        .join('')}</svg><style>svg text{white-space:pre}</style>`;
      await document.fonts.ready;
    },
    [engine, demo, mode],
  );
  await page.locator('#page').screenshot({ path: out(`demo-${demo}-${engine}-canvas-${mode}-203.png`).pathname });
  await browser.close();
  server.close();
} else if (cmd === 'compare') {
  const canvas = readPng(out(`demo-${demo}-${engine}-canvas-${mode}-203.png`));
  const thermal = readPng(out(`demo-${demo}-${engine}-203.png`));
  const pdf = readPgm(out(`demo-${demo}-${engine}-pdf-203.pgm`));
  const w = Math.min(canvas.w, thermal.w, pdf.w), h = Math.min(canvas.h, thermal.h, pdf.h);
  const ink = (img) => {
    const a = new Uint8Array(w * h);
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) a[y * w + x] = img.gray[y * img.w + x] < 128 ? 1 : 0;
    return a;
  };
  const sets = { canvas: ink(canvas), pdf: ink(pdf), thermal: ink(thermal) };
  // Share of A's ink pixels that have ink in B within one pixel.
  const near = (a, b) => {
    let n = 0, hit = 0;
    for (let y = 0; y < h; y++)
      for (let x = 0; x < w; x++) {
        if (!a[y * w + x]) continue;
        n++;
        let found = false;
        for (let dy = -1; dy <= 1 && !found; dy++)
          for (let dx = -1; dx <= 1 && !found; dx++) {
            const yy = y + dy, xx = x + dx;
            if (yy >= 0 && yy < h && xx >= 0 && xx < w && b[yy * w + xx]) found = true;
          }
        if (found) hit++;
      }
    return { ink: n, matched: hit / n };
  };
  const report = { size: [w, h], sizes: { canvas: [canvas.w, canvas.h], pdf: [pdf.w, pdf.h], thermal: [thermal.w, thermal.h] } };
  for (const [a, b] of [['canvas', 'pdf'], ['pdf', 'canvas'], ['canvas', 'thermal'], ['thermal', 'canvas'], ['pdf', 'thermal'], ['thermal', 'pdf']])
    report[`${a}->${b}`] = near(sets[a], sets[b]);
  // Overlay: black where all three agree, red only thermal, green only PDF, blue only canvas.
  const rgb = Buffer.alloc(w * h * 3, 255);
  for (let i = 0; i < w * h; i++) {
    const c = sets.canvas[i], p = sets.pdf[i], t = sets.thermal[i];
    if (!(c || p || t)) continue;
    const all = c && p && t;
    rgb[i * 3] = all ? 0 : t ? 220 : 255;
    rgb[i * 3 + 1] = all ? 0 : p ? 160 : 255;
    rgb[i * 3 + 2] = all ? 0 : c ? 220 : 255;
    if (!all && c + p + t >= 2) rgb.fill(150, i * 3, i * 3 + 3);
  }
  writeFileSync(out(`demo-${demo}-${engine}-${mode}-overlay.png`), writePng(w, h, rgb));
  // PDF text lines against the engine's lines.
  const frames = JSON.parse(readFileSync(data(`demo-${demo}.json`), 'utf8'));
  const lines = JSON.parse(readFileSync(out(`demo-${demo}-${engine}-lines.json`), 'utf8'));
  // pdftotext splits letter-spaced words and wide gaps, and the hyphen drawn at a soft hyphen
  // carries the soft hyphen as its text: compare lines without spaces and hyphen marks.
  const norm = (s) => s.replace(/[\u00AD\u2010]/g, '').replace(/[\u00A0\u202F\s]+/g, '');
  const expected = [];
  frames.forEach((f, i) => {
    const chars = [...f.text];
    for (const [a, b] of lines[i].lines) {
      let t = chars.slice(a, b).join('');
      // A line that ends at a soft hyphen shows a hyphen.
      if (/\u00AD\s*$/.test(t)) t = t.replace(/\u00AD\s*$/, '\u2010');
      if (norm(t)) expected.push({ frame: i, x: f.x, text: norm(t) });
    }
  });
  const xml = readFileSync(out(`demo-${demo}-${engine}-bbox.html`), 'utf8');
  const pdfLines = [...xml.matchAll(/<line xMin="([\d.]+)" yMin="([\d.]+)"[^>]*>([\s\S]*?)<\/line>/g)].map((m) => ({
    x: Number(m[1]) / 72 * 25400,
    y: Number(m[2]),
    text: norm([...m[3].matchAll(/<word[^>]*>([^<]*)<\/word>/g)].map((w) => w[1].replace(/&amp;/g, '&').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"')).join(' ')),
  }));
  const column = (x) => frames.reduce((best, f) => (Math.abs(f.x - x) < Math.abs(best - x) && f.x <= x + 3000 ? f.x : best), frames[0].x);
  const byCol = (arr, key) => {
    const m = new Map();
    for (const l of arr) {
      const c = key(l);
      if (!m.has(c)) m.set(c, []);
      m.get(c).push(l.text);
    }
    return m;
  };
  const e = byCol(expected, (l) => l.x);
  const pl = byCol(pdfLines.sort((a, b) => a.y - b.y), (l) => column(l.x));
  let same = 0, total = 0;
  const diffs = [];
  for (const [c, list] of e) {
    const got = pl.get(c) ?? [];
    list.forEach((t, i) => {
      total++;
      if (got[i] === t) same++;
      else diffs.push({ expected: t, pdf: got[i] });
    });
  }
  report.pdfText = { engineLines: total, pdfLinesIdentical: same, diffs: diffs.slice(0, 10) };
  console.log(JSON.stringify(report, null, 1));
}

function readPgm(url) {
  const b = readFileSync(url);
  const header = b.subarray(0, 64).toString('latin1').split(/\s+/);
  const [, w, h] = header.map(Number);
  const offset = b.indexOf(Buffer.from(`${header[3]}\n`), 2) + header[3].length + 1;
  return { w, h, gray: b.subarray(offset, offset + w * h) };
}

function readPng(url) {
  const b = readFileSync(url);
  let pos = 8, w, h, depth, type;
  const idat = [];
  while (pos < b.length) {
    const len = b.readUInt32BE(pos);
    const kind = b.toString('latin1', pos + 4, pos + 8);
    const body = b.subarray(pos + 8, pos + 8 + len);
    if (kind === 'IHDR') [w, h, depth, type] = [body.readUInt32BE(0), body.readUInt32BE(4), body[8], body[9]];
    if (kind === 'IDAT') idat.push(body);
    pos += 12 + len;
  }
  const raw = inflateSync(Buffer.concat(idat));
  const channels = { 0: 1, 2: 3, 4: 2, 6: 4 }[type];
  const bpp = Math.max(1, (channels * depth) / 8);
  const stride = Math.ceil((w * channels * depth) / 8);
  const rows = [];
  let prev = Buffer.alloc(stride);
  for (let y = 0; y < h; y++) {
    const f = raw[y * (stride + 1)];
    const line = Buffer.from(raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1)));
    for (let i = 0; i < stride; i++) {
      const a = i >= bpp ? line[i - bpp] : 0, up = prev[i], c = i >= bpp ? prev[i - bpp] : 0;
      const p = a + up - c, pa = Math.abs(p - a), pb = Math.abs(p - up), pc = Math.abs(p - c);
      const pred = [0, a, up, (a + up) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? up : c][f];
      line[i] = (line[i] + pred) & 255;
    }
    rows.push(line);
    prev = line;
  }
  const gray = new Uint8Array(w * h);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const r = rows[y];
      if (depth === 1) gray[y * w + x] = (r[x >> 3] >> (7 - (x & 7))) & 1 ? 255 : 0;
      else if (channels === 1 || channels === 2) gray[y * w + x] = r[x * channels];
      else gray[y * w + x] = (r[x * channels] + r[x * channels + 1] + r[x * channels + 2]) / 3;
    }
  return { w, h, gray };
}

function writePng(w, h, rgb) {
  const crcTable = Array.from({ length: 256 }, (_, n) => {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    return c >>> 0;
  });
  const crc = (buf) => {
    let c = 0xffffffff;
    for (const x of buf) c = crcTable[(c ^ x) & 255] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const chunk = (kind, body) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(body.length);
    const kb = Buffer.concat([Buffer.from(kind, 'latin1'), body]);
    const c = Buffer.alloc(4);
    c.writeUInt32BE(crc(kb));
    return Buffer.concat([len, kb, c]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8;
  ihdr[9] = 2;
  const raw = Buffer.alloc(h * (w * 3 + 1));
  for (let y = 0; y < h; y++) rgb.copy(raw, y * (w * 3 + 1) + 1, y * w * 3, (y + 1) * w * 3);
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
}
