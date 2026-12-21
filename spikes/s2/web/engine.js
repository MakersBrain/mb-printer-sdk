// SPDX-License-Identifier: AGPL-3.0-or-later
// Loads one spike wasm build through its raw C ABI, and draws laid-out frames as SVG text whose
// every character sits at the engine's glyph position.

export const PX_PER_MM = 3.7795275591; // CANVAS_PX_PER_MM in the editor
export const FONT_URLS = ['/fonts/dejavu-sans-400.ttf', '/fonts/dejavu-sans-700.ttf'];
export const FAMILY = 'S2 DejaVu Sans';

export async function fontBytes() {
  return Promise.all(FONT_URLS.map(async (u) => new Uint8Array(await (await fetch(u)).arrayBuffer())));
}

/** Registers DejaVu Sans 400 and 700 with the page under FAMILY, as the editor's registerFonts does. */
export async function registerBrowserFonts(fonts) {
  for (const [i, bytes] of fonts.entries()) {
    const face = new FontFace(FAMILY, bytes, { weight: i === 0 ? '400' : '700', style: 'normal' });
    document.fonts.add(await face.load());
  }
}

export class WasmEngine {
  constructor(instance) {
    this.x = instance.exports;
    this.encoder = new TextEncoder();
  }
  static async compile(url) {
    return WebAssembly.compile(await (await fetch(url)).arrayBuffer());
  }
  static async instantiate(module, fonts) {
    const instance = await WebAssembly.instantiate(module, {});
    const e = new WasmEngine(instance);
    e.x.s2_init();
    for (const f of fonts) e.addFont(f);
    return e;
  }
  addFont(bytes) {
    const p = this.x.s2_alloc(bytes.length);
    new Uint8Array(this.x.memory.buffer, p, bytes.length).set(bytes);
    return this.x.s2_add_font(p, bytes.length);
  }
  /** Lays out frames (objects) and returns the parsed results. */
  layout(frames) {
    const json = this.encoder.encode(JSON.stringify(frames));
    const p = this.x.s2_alloc(json.length);
    new Uint8Array(this.x.memory.buffer, p, json.length).set(json);
    const n = this.x.s2_layout(p, json.length);
    this.x.s2_free(p, json.length);
    if (n < 0) throw new Error('layout failed');
    const out = new Float32Array(this.x.memory.buffer, this.x.s2_out_ptr(), n);
    return parse(out);
  }
}

export function parse(out) {
  const frames = [];
  let i = 1;
  for (let f = 0; f < out[0]; f++) {
    const nl = out[i], ng = out[i + 1];
    const frame = { height: out[i + 2], scale: out[i + 3], lines: [], glyphs: [] };
    i += 4;
    for (let l = 0; l < nl; l++, i += 8)
      frame.lines.push({ start: out[i], end: out[i + 1], x: out[i + 2], baseline: out[i + 3], width: out[i + 4], height: out[i + 5], first: out[i + 6], count: out[i + 7] });
    for (let g = 0; g < ng; g++, i += 7)
      frame.glyphs.push({ id: out[i], x: out[i + 1], y: out[i + 2], run: out[i + 3], cluster: out[i + 4], font: out[i + 5], size: out[i + 6] });
    frames.push(frame);
  }
  return frames;
}

const esc = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;');
const mm = (um) => (um / 1000).toFixed(3);

/** Resolved style of run `index` of a frame (italic and underline only; the rest is on the glyph). */
function runStyle(frame, index) {
  const r = frame.runs?.[index] ?? {};
  const d = frame.defaults;
  return { italic: r.italic ?? d.italic ?? false, underline: r.underline ?? d.underline ?? false };
}

/**
 * The characters each glyph cluster stands for, with the x of each character: a cluster of
 * several characters (a ligature such as "ffi") spreads its advance over them.
 */
function clusters(frame, laid, chars, from, to, lineEnd = to) {
  const out = [];
  for (let h = from; h < to; h++) {
    const gl = laid.glyphs[h];
    if (h > from && laid.glyphs[h - 1].cluster === gl.cluster) continue;
    let k = h + 1;
    while (k < to && laid.glyphs[k].cluster === gl.cluster) k++;
    const next = k < to ? laid.glyphs[k] : undefined;
    const stop = next && next.cluster > gl.cluster ? next.cluster : gl.cluster + 1;
    let text = chars.slice(gl.cluster, stop).join('');
    // A soft hyphen shows only where the line breaks after it (the engine's last glyph).
    if (text.startsWith('\u00AD')) text = k >= to && to === lineEnd ? '\u2010' : '';
    if (text === '\n') text = ' ';
    const n = [...text].length;
    const adv = next ? next.x - gl.x : 0;
    out.push({ glyph: gl, text, xs: [...text].map((_, i) => gl.x + (n > 1 ? (adv * i) / n : 0)) });
  }
  return out;
}

/** Paragraph number of every line: lines split at line feeds into paragraphs. */
function lineParagraphs(laid, chars) {
  let para = 0, at = 0;
  return laid.lines.map((line) => {
    for (; at < line.start; at++) if (chars[at] === '\n') para++;
    return para;
  });
}

/**
 * Lines the engine justified: in a justified paragraph, every line but the paragraph's last.
 * Alignment is per paragraph (v6 paragraphs[i], else the story default).
 */
export function justifiedLines(frame, laid, chars = [...frame.text]) {
  const paras = lineParagraphs(laid, chars);
  return laid.lines.map((_, i) => {
    const align = frame.paragraphs?.[paras[i]]?.align ?? frame.defaults.align ?? 'left';
    return align === 'justify' && i + 1 < laid.lines.length && paras[i + 1] === paras[i];
  });
}

/** Pieces of one line that share a run: [run, glyph from, glyph to]. */
function linePieces(laid, line) {
  const out = [];
  const end = line.first + line.count;
  let g = line.first;
  while (g < end) {
    const run = laid.glyphs[g].run;
    let h = g;
    while (h < end && laid.glyphs[h].run === run) h++;
    out.push([run, g, h]);
    g = h;
  }
  return out;
}

/**
 * SVG for one laid-out frame, in millimetres: one <text> per line piece (one run on one line),
 * with an x for every character taken from the engine's glyph positions, so the browser draws
 * the engine's lines and never breaks or re-spaces them itself.
 */
export function frameSvg(frame, laid, piecesOnly = false) {
  const chars = [...frame.text];
  const justified = justifiedLines(frame, laid, chars);
  let out = '';
  for (const [li, line] of laid.lines.entries()) {
    // Pieces only: the browser spaces each piece itself from the engine's first x. On a line the
    // engine justified (alignment is per paragraph), word-spacing gives every space the share of
    // the box the engine added: the box width less the line's natural width, over its spaces.
    let ws = '';
    if (piecesOnly && justified[li]) {
      const spaces = (chars.slice(line.start, line.end).join('').replace(/\s+$/, '').match(/ /g) ?? []).length;
      if (spaces) ws = ` word-spacing="${mm((frame.width - line.width) / spaces)}"`;
    }
    for (const [run, g, h] of linePieces(laid, line)) {
      const cs = clusters(frame, laid, chars, g, h, line.first + line.count);
      const first = laid.glyphs[g];
      const s = runStyle(frame, run);
      const r = frame.runs?.[run] ?? {};
      const ls = r.letterSpacing ?? frame.defaults.letterSpacing ?? 0;
      const xs = piecesOnly ? mm(first.x) + (ls ? `" letter-spacing="${mm(ls)}` : '') : cs.flatMap((c) => c.xs.map(mm)).join(' ');
      const text = cs.map((c) => c.text).join('');
      out += `<text data-run="${run}"${ws} x="${xs}" y="${mm(first.y)}" font-size="${mm(first.size)}" font-weight="${first.font === 1 ? 700 : 400}"${s.italic ? ' font-style="italic"' : ''}${s.underline ? ' text-decoration="underline"' : ''}>${esc(text)}</text>`;
    }
  }
  return out;
}

/** The same frame drawn on a 2D canvas: one fillText per cluster at the engine's position. */
export function frameCanvas(ctx, frame, laid, pxPerMm) {
  const chars = [...frame.text];
  ctx.clearRect(0, 0, ctx.canvas.width, ctx.canvas.height);
  ctx.fillStyle = '#000';
  let font = '';
  for (const line of laid.lines) {
    for (const [run, g, h] of linePieces(laid, line)) {
      const first = laid.glyphs[g];
      const s = runStyle(frame, run);
      const f = `${s.italic ? 'italic ' : ''}${first.font === 1 ? 700 : 400} ${(first.size / 1000) * pxPerMm}px '${FAMILY}'`;
      if (f !== font) ctx.font = font = f;
      for (const c of clusters(frame, laid, chars, g, h, line.first + line.count)) if (c.text !== ' ') ctx.fillText(c.text, (c.glyph.x / 1000) * pxPerMm, (c.glyph.y / 1000) * pxPerMm);
    }
  }
}

export const median = (a) => {
  const s = [...a].sort((x, y) => x - y);
  return s[Math.floor(s.length / 2)];
};
export const p95 = (a) => {
  const s = [...a].sort((x, y) => x - y);
  return s[Math.min(s.length - 1, Math.ceil(s.length * 0.95) - 1)];
};
