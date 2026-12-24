/* Service worker : seul script imposé par le navigateur pour le hors-ligne (l'appli elle-même est en Rust/WebAssembly).
   Interface et données du réseau : le réseau d'abord, le cache si hors connexion. Données en direct : jamais en cache.
   Tuiles de la carte : gardées à part, d'une version à l'autre. */
const C = 'rouen-rust-v23', T = 'rouen-tiles';
const SHELL = ['./', './index.html', './app.css', './pkg/rouen.js', './pkg/rouen_bg.wasm', './data/d.json', './data/tt.json', './data/allure.json', './data/plan.json', './data/proteges.json',
  './manifest.webmanifest', './icon-192.png', './icon-512.png',
  './img/bus.webp', './img/teor.webp', './img/tram.webp', './img/abribus.webp', './img/station-tram.webp', './img/station-cyclic.webp',
  './fonts/fonts.css', './fonts/inter-latin-400-normal.woff2', './fonts/inter-latin-500-normal.woff2', './fonts/inter-latin-600-normal.woff2', './fonts/inter-latin-700-normal.woff2',
  './fonts/inter-tight-latin-600-normal.woff2', './fonts/inter-tight-latin-700-normal.woff2', './fonts/inter-tight-latin-800-normal.woff2'];
self.addEventListener('install', e => { e.waitUntil(caches.open(C).then(c => c.addAll(SHELL)).then(() => self.skipWaiting())); });
self.addEventListener('activate', e => {
  e.waitUntil(caches.keys().then(k => Promise.all(k.filter(x => x !== C && x !== T).map(x => caches.delete(x)))).then(() => self.clients.claim()));
});
self.addEventListener('fetch', e => {
  const r = e.request, u = new URL(r.url);
  if (r.method !== 'GET') return;
  if (u.hostname === 'tiles.openfreemap.org') {
    const fixe = /^\/planet\/\d/.test(u.pathname);
    e.respondWith(caches.open(T).then(c => fixe
      ? c.match(r).then(h => h || fetch(r).then(n => { if (n.ok) c.put(r, n.clone()); return n; }))
      : fetch(r).then(n => { if (n.ok) c.put(r, n.clone()); return n; }).catch(() => c.match(r).then(h => h || Response.error()))));
    return;
  }
  if (u.origin !== location.origin) return;
  e.respondWith(fetch(r, { cache: 'no-cache' }).then(n => {
    if (n.ok) { const cp = n.clone(); caches.open(C).then(c => c.put(r, cp)); }
    return n;
  }).catch(() => caches.match(r, { ignoreSearch: r.mode === 'navigate' }).then(h => h || (r.mode === 'navigate' ? caches.match('./index.html') : Response.error()))));
});
