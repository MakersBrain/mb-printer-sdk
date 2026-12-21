// SPDX-License-Identifier: AGPL-3.0-or-later
// Today's canvas text, rebuilt from ui/canvas/text-fit.ts and ElementLayer.svelte: an HTML box
// that the browser lays out with CSS. Reads back where Chromium broke the lines, and times the
// same 200-frame document and keystroke case for comparison with the engine path.
import { fontBytes, registerBrowserFonts, PX_PER_MM, FAMILY, WasmEngine, frameSvg, median, p95 } from './engine.js';

const json = async (u) => (await fetch(u)).json();
const now = () => performance.now();
const nextFrame = () => new Promise((r) => requestAnimationFrame(() => r()));
const stack = `'${FAMILY}',sans-serif`;

function resolve(frame, run) {
  const d = frame.defaults;
  return {
    font: run.font ?? d.font ?? 0,
    size: run.size ?? d.size ?? 4000,
    italic: run.italic ?? d.italic ?? false,
    underline: run.underline ?? d.underline ?? false,
    ls: run.letterSpacing ?? d.letterSpacing ?? 0,
  };
}

/** The canvas's HTML for one frame, following textBoxStyle, textStyle, RUNS_BODY and runStyle. */
function frameHtml(frame) {
  const d = resolve(frame, {});
  const wraps = frame.overflow === 'word-wrap' || frame.overflow === 'auto-height';
  const lh = (frame.defaults.lineHeight ?? 1200) / 1000;
  const px = (um) => (um / 1000) * PX_PER_MM;
  const body =
    `font-family:${stack};font-weight:${d.font === 1 ? 700 : 400};font-size:${px(d.size)}px;letter-spacing:${px(d.ls)}px;` +
    `line-height:${lh};text-align:${frame.defaults.align ?? 'left'};white-space:${wraps ? 'pre-wrap' : 'pre'};overflow-wrap:${wraps ? 'anywhere' : 'normal'}` +
    (d.italic ? ';font-style:italic' : '') +
    (frame.runs.length ? ';font-size:0;text-decoration:none' : '');
  const esc = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;');
  const inner = frame.runs.length
    ? frame.runs
        .map((r) => {
          const s = resolve(frame, r);
          return `<span style="font-family:${stack};font-weight:${s.font === 1 ? 700 : 400};font-size:${px(s.size)}px;letter-spacing:${px(s.ls)}px;font-style:${s.italic ? 'italic' : 'normal'};text-decoration:${s.underline ? 'underline' : 'none'}">${esc(r.text)}</span>`;
        })
        .join('')
    : esc(frame.text);
  return `<div class="element" style="width:${px(frame.width)}px;height:${px(frame.height)}px"><span style="display:flex;align-items:center;overflow:${frame.overflow === 'auto-height' ? 'visible' : 'hidden'}"><span class="text-body" style="${body}">${inner}</span></span></div>`;
}

/** Line starts as Chromium laid them out: [[start, end], ...] in characters. */
function readLines(frame, el) {
  const body = el.querySelector('.text-body');
  const walker = document.createTreeWalker(body, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  const lines = [];
  let index = 0;
  let current = null;
  let lastCenter = -Infinity;
  const minSize = Math.min(...(frame.runs.length ? frame.runs : [{}]).map((r) => resolve(frame, r).size)) / 1000 * PX_PER_MM;
  const threshold = 0.45 * minSize * Math.min(1.1, (frame.defaults.lineHeight ?? 1200) / 1000);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const text = node.data;
    for (let i = 0; i < text.length; ) {
      const cp = text.codePointAt(i);
      const len = cp > 0xffff ? 2 : 1;
      const ch = String.fromCodePoint(cp);
      range.setStart(node, i);
      range.setEnd(node, i + len);
      const rects = [...range.getClientRects()].filter((r) => r.height > 0);
      if (ch === '\n') {
        if (current) current[1] = index + 1;
        current = null;
        lastCenter = -Infinity;
      } else if (rects.length) {
        const r = rects[rects.length - 1];
        const center = (r.top + r.bottom) / 2;
        if (!current || center > lastCenter + threshold) {
          if (current) current[1] = index;
          current = [index, index + 1];
          lines.push(current);
          lastCenter = center;
        } else {
          current[1] = index + 1;
          lastCenter = Math.max(lastCenter, center);
        }
      } else if (current) current[1] = index + 1;
      index++;
      i += len;
    }
  }
  return { lines };
}

window.s2c = {
  async setup() {
    this.fonts = await fontBytes();
    await registerBrowserFonts(this.fonts);
    await document.fonts.ready;
  },
  /** Chromium's own line breaks for a frames file, with or without the editor's `.element span` flex rule. */
  async browserLines(file, flexRuns) {
    document.body.classList.toggle('flex-runs', flexRuns);
    const frames = await json(`/data/${file}`);
    const host = document.getElementById('host');
    host.innerHTML = frames.map(frameHtml).join('');
    await document.fonts.ready;
    const els = host.querySelectorAll('.element');
    return frames.map((f, i) => readLines(f, els[i]));
  },
  /**
   * The other way to draw engine lines: one <text> per piece with only its first x, so the
   * browser shapes and spaces the piece itself. Returns the largest gap, in CSS px at 100 %,
   * between where Chromium ends each piece and where the engine ends it.
   */
  /**
   * How far Chromium's own spacing moves characters from the engine's positions when only each
   * piece's first x is given (the piece mode the record recommends), at a zoom (1 = 100 %).
   * Every visible character of every piece is compared, justified frames included. Also checks
   * the exact mode, where every character gets the engine's x.
   */
  async drift(engineUrl, file, zoom = 1) {
    const module = await WasmEngine.compile(engineUrl);
    const e = await WasmEngine.instantiate(module, this.fonts);
    const frames = await json(`/data/${file}`);
    const laid = e.layout(frames);
    const svg = document.getElementById('svg');
    svg.style.width = svg.style.height = `${1512 * zoom}px`;
    const pxPerMm = PX_PER_MM * zoom;
    const pieceMax = [];
    let worst = 0, worstAt = '', exactWorst = 0, chars = 0;
    for (const [fi, f] of frames.entries()) {
      svg.innerHTML = frameSvg(f, laid[fi]);
      const exact = [...svg.querySelectorAll('text')].map((t) => t.getAttribute('x').split(' ').map(Number));
      for (const [k, t] of [...svg.querySelectorAll('text')].entries())
        for (let c = 0; c < Math.min(exact[k].length, t.getNumberOfChars()); c++)
          exactWorst = Math.max(exactWorst, Math.abs(t.getStartPositionOfChar(c).x - exact[k][c]) * pxPerMm);
      svg.innerHTML = frameSvg(f, laid[fi], true);
      const pieces = [...svg.querySelectorAll('text')];
      if (pieces.length !== exact.length) throw new Error(`piece count differs in ${f.name}`);
      for (const [k, t] of pieces.entries()) {
        const content = t.textContent;
        let n = Math.min(t.getNumberOfChars(), exact[k].length);
        while (n > 1 && content[n - 1] === ' ') n--;
        let m = 0;
        for (let c = 1; c < n; c++) {
          m = Math.max(m, Math.abs(t.getStartPositionOfChar(c).x - exact[k][c]) * pxPerMm);
          chars++;
        }
        if (n < 2) continue;
        pieceMax.push(m);
        if (m > worst) { worst = m; worstAt = `${f.name ?? fi}: ${content.slice(0, 40)}`; }
      }
    }
    svg.style.width = svg.style.height = '1512px';
    const sorted = pieceMax.sort((x, y) => x - y);
    return {
      zoom, pieces: sorted.length, chars,
      meanPieceDriftPx: sorted.reduce((x, y) => x + y, 0) / sorted.length,
      p95PieceDriftPx: sorted[Math.ceil(sorted.length * 0.95) - 1],
      maxDriftPx: worst, worstAt,
      piecesOver1Px: sorted.filter((d) => d > 1).length,
      exactPathMaxErrorPx: exactWorst,
    };
  },
  /**
   * Today's path for the 200 frames: HTML boxes laid out by CSS, and typing into one of them.
   * Times run to after the next frame's style, layout and paint, as in bench.js.
   */
  async htmlTimings(rounds) {
    const frames = await json('/data/frames-200.json');
    const keys = await json('/data/frames-keystroke.json');
    const host = document.getElementById('host');
    const channel = new MessageChannel();
    const afterRender = () => new Promise((r) => { channel.port1.onmessage = () => r(now()); channel.port2.postMessage(0); });
    const cold = [], key = [];
    for (let k = 0; k < rounds; k++) {
      host.innerHTML = '';
      await nextFrame();
      const t0 = now();
      host.innerHTML = frames.map(frameHtml).join('');
      cold.push((await afterRender()) - t0);
    }
    host.children[77].scrollIntoView({ block: 'center', inline: 'center' });
    await nextFrame();
    await nextFrame();
    for (let r = 0; r < 2; r++) {
      for (const state of keys) {
        await nextFrame();
        const t0 = now();
        host.children[77].outerHTML = frameHtml(state);
        key.push((await afterRender()) - t0);
      }
    }
    const s = (v) => ({ n: v.length, median: median(v), p95: p95(v), min: Math.min(...v), max: Math.max(...v) });
    return { htmlCold200ToPaint: s(cold), htmlKeyToPaint: s(key) };
  },
};
