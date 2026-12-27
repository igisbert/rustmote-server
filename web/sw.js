// Rustmote service worker: static shell from cache, everything else from
// network. The version placeholder is replaced by the server at build time
// routing (see web::service_worker) with CARGO_PKG_VERSION.
const CACHE = "rustmote-__CACHE_VERSION__";

self.addEventListener("install", () => {
  self.skipWaiting();
});

self.addEventListener("activate", event => {
  event.waitUntil((async () => {
    const keys = await caches.keys();
    await Promise.all(keys.filter(k => k !== CACHE).map(k => caches.delete(k)));
    await self.clients.claim();
  })());
});

self.addEventListener("fetch", event => {
  const { request } = event;
  if (request.method !== "GET") return;
  const url = new URL(request.url);
  if (url.origin !== location.origin) return;
  // API, setup and downloads always go to the network, never the cache.
  if (url.pathname.startsWith("/api/") || url.pathname.startsWith("/setup")) return;

  if (request.mode === "navigate") {
    event.respondWith(
      fetch(request)
        .then(res => {
          if (res.ok) {
            const copy = res.clone();
            caches.open(CACHE).then(cache => cache.put("/", copy));
          }
          return res;
        })
        .catch(async () => {
          const cache = await caches.open(CACHE);
          return (await cache.match("/")) || Response.error();
        }),
    );
    return;
  }

  const isStatic = url.pathname.startsWith("/assets/")
    || url.pathname === "/manifest.webmanifest";
  if (!isStatic) return;

  event.respondWith((async () => {
    const cache = await caches.open(CACHE);
    const cached = await cache.match(request, { ignoreSearch: true });
    const network = fetch(request)
      .then(res => {
        if (res.ok) cache.put(request, res.clone());
        return res;
      })
      .catch(() => cached);
    return cached || network;
  })());
});
