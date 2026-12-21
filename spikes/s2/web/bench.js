// SPDX-License-Identifier: AGPL-3.0-or-later
// Browser timings for one engine build. Driven by run.mjs through window.s2.
//
// Draw modes: "svg" puts every character at the engine's x in SVG <text>; "canvas" draws each
// frame on its own 2D canvas with one fillText per glyph cluster.
//
// "toPaint" times run from the start of the work, which begins right after an animation frame
// callback, to a message posted then, which runs after that frame's style, layout and paint:
// the main-thread cost of showing the change, without the wait for vsync.
import { WasmEngine, fontBytes, registerBrowserFonts, frameSvg, frameCanvas, median, p95, PX_PER_MM, FAMILY } from './engine.js';

const json = async (u) => (await fetch(u)).json();
const now = () => performance.now();
const nextFrame = () => new Promise((r) => requestAnimationFrame(() => r()));
const channel = new MessageChannel();
const afterRender = () =>
  new Promise((r) => {
    channel.port1.onmessage = () => r(now());
    channel.port2.postMessage(0);
  });

const COLS = 10;
const place = (i) => [(i % COLS) * 140, Math.floor(i / COLS) * 160]; // mm

window.s2 = {
  async setup(engineUrl, mode = 'svg') {
    this.mode = mode;
    this.fonts = await fontBytes();
    await registerBrowserFonts(this.fonts);
    const t0 = now();
    this.module = await WasmEngine.compile(engineUrl);
    const t1 = now();
    this.doc = await json('/data/frames-200.json');
    this.keys = await json('/data/frames-keystroke.json');
    const host = document.getElementById('host');
    host.innerHTML = '';
    if (mode === 'svg') {
      const svg = document.getElementById('canvas');
      svg.setAttribute('font-family', FAMILY);
      svg.setAttribute('viewBox', '0 0 1400 3200');
      svg.style.width = `${1400 * PX_PER_MM}px`;
      svg.innerHTML = this.doc.map((_, i) => `<g id="f${i}" transform="translate(${place(i).join(' ')})"></g>`).join('');
      this.slots = this.doc.map((_, i) => document.getElementById(`f${i}`));
    } else if (mode === 'svgframe' || mode === 'svgpiece') {
      // One small <svg> per frame, placed like the editor's element boxes.
      document.getElementById('canvas').innerHTML = '';
      this.slots = this.doc.map((f, i) => {
        const [x, y] = place(i);
        const w = f.width / 1000 + 20, h = f.height / 1000;
        host.insertAdjacentHTML('beforeend', `<svg viewBox="0 0 ${w} ${h}" font-family="${FAMILY}" style="position:absolute;left:${x * PX_PER_MM}px;top:${y * PX_PER_MM}px;width:${w * PX_PER_MM}px;height:${h * PX_PER_MM}px"></svg>`);
        return host.lastElementChild;
      });
    } else {
      document.getElementById('canvas').innerHTML = '';
      this.slots = this.doc.map((f, i) => {
        const c = document.createElement('canvas');
        const [x, y] = place(i);
        c.width = Math.ceil((f.width / 1000 + 20) * PX_PER_MM);
        c.height = Math.ceil((f.height / 1000) * PX_PER_MM);
        c.style.cssText = `position:absolute;left:${x * PX_PER_MM}px;top:${y * PX_PER_MM}px`;
        host.appendChild(c);
        return c.getContext('2d');
      });
    }
    return { compileMs: t1 - t0 };
  },

  draw(i, frame, laid) {
    if (this.mode === 'svg' || this.mode === 'svgframe' || this.mode === 'svgpiece') {
      this.slots[i].innerHTML = frameSvg(frame, laid, this.mode === 'svgpiece');
      return this.slots[i].getBBox();
    }
    frameCanvas(this.slots[i], frame, laid, PX_PER_MM);
  },

  /** Fresh instance + fonts, then the first layout of 200 frames and drawing them all. */
  async cold(n) {
    const inst = [], first = [], draw = [], paint = [];
    for (let k = 0; k < n; k++) {
      await nextFrame();
      const t0 = now();
      const e = await WasmEngine.instantiate(this.module, this.fonts);
      const t1 = now();
      const laid = e.layout(this.doc);
      const t2 = now();
      for (let i = 0; i < this.doc.length; i++) this.draw(i, this.doc[i], laid[i]);
      const t3 = now();
      const t4 = await afterRender();
      inst.push(t1 - t0);
      first.push(t2 - t1);
      draw.push(t3 - t2);
      paint.push(t4 - t1);
    }
    return summary({ instantiateAndFonts: inst, layout200: first, draw200: draw, layoutDraw200ToPaint: paint });
  },

  /** Same instance: layout of all 200 frames again. */
  async warm(n) {
    const e = await WasmEngine.instantiate(this.module, this.fonts);
    e.layout(this.doc);
    const t = [];
    for (let k = 0; k < n; k++) {
      await nextFrame();
      const t0 = now();
      e.layout(this.doc);
      t.push(now() - t0);
    }
    return summary({ layout200warm: t });
  },

  /**
   * Typing into one body frame of the 200: each keystroke lays out that frame alone (the other
   * 199 keep their cached layout) and redraws it.
   */
  async keystrokes(rounds) {
    const e = await WasmEngine.instantiate(this.module, this.fonts);
    const laid = e.layout(this.doc);
    for (let i = 0; i < this.doc.length; i++) this.draw(i, this.doc[i], laid[i]);
    const slot = 77;
    const layoutT = [], drawT = [], paintT = [];
    for (let r = 0; r < rounds; r++) {
      for (const state of this.keys) {
        await nextFrame();
        const t0 = now();
        const [one] = e.layout([state]);
        const t1 = now();
        this.draw(slot, state, one);
        const t2 = now();
        const t3 = await afterRender();
        layoutT.push(t1 - t0);
        drawT.push(t2 - t1);
        paintT.push(t3 - t0);
      }
    }
    return summary({ keyLayout: layoutT, keyDraw: drawT, keyToPaint: paintT });
  },
};

function summary(obj) {
  const out = {};
  for (const [k, v] of Object.entries(obj)) out[k] = { n: v.length, median: median(v), p95: p95(v), min: Math.min(...v), max: Math.max(...v) };
  return out;
}
