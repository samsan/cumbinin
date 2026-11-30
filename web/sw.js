// Service worker: rende Cumbinin installabile come app e la fa funzionare anche offline.
//
// Strategia "prima la rete": online si vede sempre l'ultima versione pubblicata (niente
// versioni della cache da aggiornare a ogni rilascio); senza rete si usa la copia salvata.
// Tutti i percorsi sono relativi, così funziona anche in una sottocartella (GitHub Pages).

const CACHE = 'cumbinin';

// Salvati all'installazione: dopo la prima visita l'app parte anche offline.
// Devono esistere tutti in dist/ (vedi scripts/build-web.sh), altrimenti l'installazione fallisce.
const SHELL = [
  './',
  'style.css',
  'pkg/cumbinin_app.js',
  'pkg/cumbinin_app_bg.wasm',
  'assets/fvg.bin',
  'fonts/Cinzel.woff',
  'manifest.webmanifest',
  'icons/icon.svg',
  'icons/icon-192.png',
  'flags/udine.svg',
  'flags/trieste.png',
  'flags/gorizia.png',
  'flags/pordenone.svg',
];

self.addEventListener('install', (e) => {
  e.waitUntil(caches.open(CACHE).then((c) => c.addAll(SHELL)).then(() => self.skipWaiting()));
});

self.addEventListener('activate', (e) => e.waitUntil(self.clients.claim()));

self.addEventListener('fetch', (e) => {
  const req = e.request;
  if (req.method !== 'GET' || new URL(req.url).origin !== location.origin) return;
  e.respondWith(
    fetch(req)
      .then((res) => {
        if (res.ok) {
          const copy = res.clone();
          e.waitUntil(caches.open(CACHE).then((c) => c.put(req, copy)));
        }
        return res;
      })
      .catch(async () => {
        const hit = await caches.match(req, { ignoreSearch: true });
        // Una pagina aperta offline (es. index.html o un link con parametri) riceve l'app.
        return hit || (req.mode === 'navigate' && (await caches.match('./'))) || Response.error();
      }),
  );
});
