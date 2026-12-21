// SPDX-License-Identifier: AGPL-3.0-or-later
// Spike S3: the inputs and the "first call" each variant is timed on. Shared by
// the page (inline host) and the worker (worker host).

const toBase64 = (bytes) => {
  let text = '';
  for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(text);
};

/** Fetches the font and builds a 50 x 30 mm, 203 dpi label: two text boxes in DejaVu Sans, a QR code, a barcode and a frame. */
export async function loadInputs() {
  const font = new Uint8Array(await (await fetch('/bench/inputs/dejavu-sans-400.ttf')).arrayBuffer());
  const sha256 = [...new Uint8Array(await crypto.subtle.digest('SHA-256', font))]
    .map((byte) => byte.toString(16).padStart(2, '0'))
    .join('');
  const transform = (x, y, width, height) => ({ x, y, width, height, rotationMillidegrees: 0 });
  const label = {
    version: 4,
    name: 'spike-s3 label',
    media: {
      width: 50000,
      height: 30000,
      unit: 'micrometre',
      dpi: 203,
      orientation: 'landscape',
      printableBounds: { x: 0, y: 0, width: 50000, height: 30000 },
      shape: 'rectangle',
    },
    coordinateSystem: { unit: 'micrometre', origin: 'top-left', rounding: 'half-away-from-zero' },
    elements: [
      { type: 'rectangle', id: 'frame', transform: transform(500, 500, 49000, 29000), zOrder: 0, strokeWidth: 300, fill: false },
      {
        type: 'text', id: 'title', transform: transform(2000, 2000, 30000, 8000), zOrder: 1,
        text: 'Atelier de printemps', fontResource: 'font', fontSize: 3200,
        horizontalAlign: 'left', verticalAlign: 'top', overflow: 'word-wrap',
      },
      {
        type: 'text', id: 'body', transform: transform(2000, 11000, 30000, 12000), zOrder: 2,
        text: 'Samedi 14 mars, 10 h a 17 h. Tasse en gres, emaillage et cuisson comprises. 45 EUR.',
        fontResource: 'font', fontSize: 2000, horizontalAlign: 'left', verticalAlign: 'top', overflow: 'word-wrap',
      },
      { type: 'qr-code', id: 'qr', transform: transform(34000, 2000, 14000, 14000), zOrder: 3, data: 'https://example.org/atelier', errorCorrection: 'M' },
      { type: 'barcode', id: 'bar', transform: transform(2000, 24000, 30000, 5000), zOrder: 4, data: 'MB-2026', symbology: 'code39', humanReadable: false },
    ],
    resources: [{ id: 'font', mediaType: 'font/ttf', sha256, dataBase64: toBase64(font) }],
    fields: [{ key: 'name', label: 'Name' }],
    extensions: {},
  };
  return { font, labelJson: JSON.stringify(label) };
}

/** The call a host makes first with this variant; returns a short check value. */
export function firstCall(variant, api, inputs) {
  const template = () => api.evaluateTemplate('Hello {{name}}', '{"name":"Ada"}');
  switch (variant.replace(/-(shipped|lto|lto-oz)$/, '')) {
    case 'full':
    case 'v-render':
    case 'v-render-noimport':
      return `${template()} png=${api.renderPng(inputs.labelJson).length}`;
    case 'v-inline':
      return `${template()} measure=${api.measureDocument(inputs.labelJson).length}`;
    case 'v-text':
    case 'full-text':
      return `${template()} text=${api.spikeMeasureText(inputs.font, 'Tasse en gres, emaillage et cuisson comprises.', 16, 240, 0).join('x')}`;
    case 'inline-parley':
    case 'full-parley':
    case 'inline-parley-o3':
    case 'full-parley-o3':
      return `${template()} parley=${api.spikeParleyLayout(inputs.font, 'Samedi 14 mars, 10 h a 17 h. Tasse en gres, emaillage et cuisson comprises.', 16, 240).join('x')}`;
    case 'v-eval':
      return template();
    case 'v-printer':
      return `caps=${api.printerCapabilities().length} media=${api.mediaPresets('m02').length}`;
    default:
      throw new Error(`no first call for ${variant}`);
  }
}
