const cacheName = "agent-hud-remote-v2";
const shell = ["/", "/index.html", "/app.js", "/view.js", "/timeline.js", "/styles.css", "/icon.svg", "/manifest.webmanifest",
  "/locales/en.json", "/locales/zh-CN.json", "/locales/ja.json"];
self.addEventListener("install", event => {
  event.waitUntil(caches.open(cacheName).then(cache => cache.addAll(shell)));
});
self.addEventListener("activate", event => {
  event.waitUntil(caches.keys().then(keys => Promise.all(
    keys.filter(key => key.startsWith("agent-hud-remote-") && key !== cacheName).map(key => caches.delete(key)),
  )));
});
self.addEventListener("fetch", event => {
  const url = new URL(event.request.url);
  if (event.request.method !== "GET" || url.origin !== self.location.origin || url.search || !shell.includes(url.pathname)) return;
  event.respondWith(fetch(event.request).catch(() => caches.match(event.request)));
});
