// Service worker minimal de Binome (docs/telephone.md) : quand le PC ne répond
// pas, la page « injoignable » remplace l'erreur du navigateur. Rien d'autre
// n'est gardé : ni données, ni API, et jamais une réponse à la place du moteur.

const FAMILLE = "binome-injoignable-";
const CACHE = `${FAMILLE}1`;
const PAGE = "/injoignable.html";
const THEME = "/binome.css";

self.addEventListener("install", (e) => {
  const frais = [PAGE, THEME].map((u) => new Request(u, { cache: "reload" }));
  e.waitUntil(
    caches
      .open(CACHE)
      .then((c) => c.addAll(frais))
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener("activate", (e) => {
  e.waitUntil(
    caches
      .keys()
      // Les dictées en attente (src/attente.ts) ont leur propre cache : on n'y touche pas.
      .then((noms) => Promise.all(noms.filter((n) => n.startsWith(FAMILLE) && n !== CACHE).map((n) => caches.delete(n))))
      .then(() => self.clients.claim()),
  );
});

self.addEventListener("fetch", (e) => {
  const { url, mode, method } = e.request;
  const { pathname, origin } = new URL(url);
  if (method !== "GET" || origin !== self.location.origin || pathname.startsWith("/api/")) return;
  const secours = mode === "navigate" ? PAGE : pathname === THEME ? THEME : null;
  if (!secours) return;
  e.respondWith(
    fetch(e.request).then(
      // 502 à 504 : le relais (Tailscale Serve) répond, mais pas le PC derrière.
      (r) => ([502, 503, 504].includes(r.status) ? caches.match(secours) : r),
      () => caches.match(secours),
    ),
  );
});

// Une notification touchée (src/notifications.ts) ramène à la page du projet.
self.addEventListener("notificationclick", (e) => {
  e.notification.close();
  const adresse = new URL(e.notification.data ?? "/", self.location.origin).href;
  e.waitUntil(
    self.clients.matchAll({ type: "window", includeUncontrolled: true }).then((pages) => {
      const page = pages.find((p) => p.url.split("#")[0] === adresse);
      return page ? page.focus() : self.clients.openWindow(adresse);
    }),
  );
});
