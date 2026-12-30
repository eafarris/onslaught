// Onslaught offline cache, build d7a7bfa7f775
const CACHE = "onslaught-d7a7bfa7f775";
const FILES = ["./", "index.html", "onslaught.html"];
self.addEventListener("install", e => {
  e.waitUntil(caches.open(CACHE).then(c => c.addAll(FILES)).then(() => self.skipWaiting()));
});
self.addEventListener("activate", e => {
  e.waitUntil(caches.keys()
    .then(keys => Promise.all(keys.filter(k => k !== CACHE).map(k => caches.delete(k))))
    .then(() => self.clients.claim()));
});
// Network first, so an update shows up on the very next launch; fall back
// to the saved copy when offline or the network is too slow.
self.addEventListener("fetch", e => {
  if (e.request.method !== "GET") return;
  const fromCache = () => caches.match(e.request, { ignoreSearch: true });
  const net = fetch(e.request).then(r => {
    if (r.ok) { const copy = r.clone(); caches.open(CACHE).then(c => c.put(e.request, copy)); }
    return r;
  });
  const slow = new Promise(res => setTimeout(res, 4000)).then(fromCache);
  e.respondWith(Promise.race([net.catch(fromCache), slow.then(r => r || net)])
    .then(r => r || fromCache()));
});
