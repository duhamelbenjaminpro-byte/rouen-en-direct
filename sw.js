/* Garde l'interface en cache pour un démarrage rapide ; les données en direct ne sont jamais mises en cache.
   Les tuiles de la carte (fond OpenFreeMap) sont gardées à part, d'une version à l'autre : la carte s'affiche sans attendre le réseau. */
const C='rouen-direct-v88',T='rouen-tiles',SHELL=['./','./index.html','./manifest.webmanifest','./icon-192.png','./icon-512.png','./vendor/leaflet.min.js','./vendor/leaflet.min.css','./vendor/maplibre-gl.js','./vendor/maplibre-gl.min.css','./vendor/leaflet-maplibre-gl.js','./vendor/leaflet.polylineoffset.js','./vendor/liquid-glass.js','./vendor/liquid-glass.css','./img/fleche-nav.webp','./img/pin-position.webp','./img/bus.webp','./img/teor.webp','./img/tram.webp','./img/abribus.webp','./img/station-tram.webp','./img/station-cyclic.webp','./img/cathedrale.webp','./img/gros-horloge.webp','./img/kindarena.webp','./img/pont-flaubert.webp','./img/pont-routier.webp','./fonts/fonts.css','./fonts/inter-latin-400-normal.woff2','./fonts/inter-latin-500-normal.woff2','./fonts/inter-latin-600-normal.woff2','./fonts/inter-tight-latin-600-normal.woff2','./fonts/inter-tight-latin-700-normal.woff2','./fonts/inter-tight-latin-800-normal.woff2'];
self.addEventListener('install',e=>{e.waitUntil(caches.open(C).then(c=>c.addAll(SHELL)).then(()=>self.skipWaiting()))});
self.addEventListener('activate',e=>{e.waitUntil(caches.keys().then(k=>Promise.all(k.filter(x=>x!==C&&x!==T).map(x=>caches.delete(x)))).then(()=>self.clients.claim()))});
self.addEventListener('fetch',e=>{const u=new URL(e.request.url);if(e.request.method!=='GET')return;
  if(u.hostname==='tiles.openfreemap.org'){
    /* tuiles, polices et pictos datés : immuables → le cache d'abord ; styles et index : le réseau d'abord */
    const fixe=/^\/(planet\/\d|fonts\/|sprites\/|natural_earth\/)/.test(u.pathname);
    e.respondWith(caches.open(T).then(c=>fixe?c.match(e.request).then(r=>r||fetch(e.request).then(n=>{if(n.ok)c.put(e.request,n.clone());return n})):
      fetch(e.request).then(n=>{if(n.ok)c.put(e.request,n.clone());return n}).catch(()=>c.match(e.request).then(r=>r||Response.error()))));return}
  if(u.origin!==location.origin)return;
  e.respondWith(fetch(e.request,{cache:'no-cache'}).then(r=>{if(r.ok){const cp=r.clone();caches.open(C).then(c=>c.put(e.request,cp))}return r}).catch(()=>caches.match(e.request,{ignoreSearch:e.request.mode==='navigate'}).then(r=>r||(e.request.mode==='navigate'?caches.match('./index.html'):Response.error()))))});
