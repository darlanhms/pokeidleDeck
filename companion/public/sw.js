const CACHE = "pokeidle-companion-v3";
const SHELL = [
  "/",
  "/app.js",
  "/crypto.js",
  "/manifest.webmanifest",
  "/icons/icon-192.png",
  "/icons/icon-512.png",
  "/icons/apple-touch-icon.png",
  "/vendor/jsQR.js",
];

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches
      .open(CACHE)
      .then((c) => c.addAll(SHELL))
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((nomes) => Promise.all(nomes.filter((n) => n !== CACHE).map((n) => caches.delete(n))))
      .then(() => self.clients.claim()),
  );
});

// "/" e não "/index.html": o Workers Assets redireciona /index.html para /, e resposta redirecionada no cache quebra a navegação.
// Rede primeiro para pegar versões novas do app; o cache só segura o app aberto sem internet.
self.addEventListener("fetch", (event) => {
  const req = event.request;
  const url = new URL(req.url);
  if (req.method !== "GET" || url.origin !== self.location.origin || url.pathname.startsWith("/relay/")) return;
  const chave = req.mode === "navigate" ? "/" : req;
  event.respondWith(
    fetch(req)
      .then((resp) => {
        if (resp.ok) {
          const copia = resp.clone();
          caches.open(CACHE).then((c) => c.put(chave, copia));
        }
        return resp;
      })
      .catch(() => caches.match(chave).then((r) => r || caches.match("/"))),
  );
});

self.addEventListener("push", (event) => {
  let dados = {};
  try {
    dados = event.data?.json() ?? {};
  } catch {
    dados = { body: event.data?.text() };
  }
  event.waitUntil(
    self.registration.showNotification(dados.title || "PokeIdle Deck", {
      body: dados.body || "",
      tag: dados.tag,
      icon: "/icons/icon-192.png",
      badge: "/icons/icon-192.png",
      data: { url: "/" },
    }),
  );
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil(
    self.clients.matchAll({ type: "window", includeUncontrolled: true }).then((janelas) => {
      const aberta = janelas.find((j) => new URL(j.url).origin === self.location.origin);
      if (aberta) return aberta.focus();
      return self.clients.openWindow(event.notification.data?.url || "/");
    }),
  );
});
