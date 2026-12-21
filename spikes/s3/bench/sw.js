// SPDX-License-Identifier: AGPL-3.0-or-later
// Spike S3: the fetch strategy of mb-studio's apps/pwa/public/sw.js, reduced to
// what the benchmark needs. Navigations go to the network first and fall back
// to the cache; every other same-origin GET is answered from Cache Storage
// first and cached on its first fetch, so the WASM module is cached lazily,
// the first time the page loads it.
const CACHE = 'spike-s3';

async function fetchAndCache(request) {
  const response = await fetch(request);
  if (response.ok && response.type === 'basic' && !response.redirected) {
    const copy = response.clone();
    void caches.open(CACHE).then((cache) => cache.put(request, copy));
  }
  return response;
}

self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (event) => event.waitUntil(self.clients.claim()));
self.addEventListener('fetch', (event) => {
  if (event.request.method !== 'GET' || new URL(event.request.url).origin !== self.location.origin) return;
  event.respondWith(
    event.request.mode === 'navigate'
      ? fetchAndCache(new Request(event.request, { cache: 'no-cache' })).catch(() =>
          caches.match(event.request, { ignoreSearch: true }),
        )
      : caches.match(event.request).then((hit) => hit ?? fetchAndCache(event.request)),
  );
});
