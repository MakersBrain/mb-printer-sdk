// SPDX-License-Identifier: AGPL-3.0-or-later
// Spike S3: static server for the start-up benchmark. Serves spikes/s3 (the
// bench page and the built variants under out/) on 127.0.0.1. WASM and JS
// under out/ get a long immutable Cache-Control, as hashed Vite assets do in
// production; the page and the service worker are revalidated every time.
// GET /__down and /__up switch the server off and on for the offline check:
// context.setOffline does not reach a service worker's own fetches (see
// mb-studio scripts/test-pwa-release.mjs), so the server drops them instead.
// Usage: node server.mjs <port>
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { extname, join, normalize } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const port = Number(process.argv[2] ?? 4317);
const types = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.json': 'application/json',
  '.wasm': 'application/wasm',
  '.ttf': 'font/ttf',
};

let down = false;
createServer(async (request, response) => {
  const url = new URL(request.url, 'http://localhost');
  if (url.pathname === '/__down' || url.pathname === '/__up') {
    down = url.pathname === '/__down';
    response.writeHead(204).end();
    return;
  }
  if (down) {
    request.socket.destroy();
    return;
  }
  // The service worker lives at the root so its scope covers the page.
  const path = url.pathname === '/sw.js' ? '/bench/sw.js' : url.pathname;
  const file = normalize(join(root, decodeURIComponent(path)));
  if (!file.startsWith(root)) {
    response.writeHead(403).end();
    return;
  }
  try {
    const body = await readFile(file);
    const immutable = path.startsWith('/out/') || path.startsWith('/bench/inputs/');
    response.writeHead(200, {
      'Content-Type': types[extname(file)] ?? 'application/octet-stream',
      'Content-Length': body.length,
      'Cache-Control': immutable ? 'public, max-age=31536000, immutable' : 'no-cache',
      // VALIDATORS=1: also send Last-Modified and an ETag (code cache check).
      ...(process.env.VALIDATORS
        ? { 'Last-Modified': new Date(0).toUTCString(), ETag: `"${body.length}"` }
        : {}),
    });
    response.end(body);
  } catch {
    response.writeHead(404).end();
  }
}).listen(port, '127.0.0.1', () => console.log(`serving ${root} on http://127.0.0.1:${port}/`));
