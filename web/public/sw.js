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
  if (method === "POST" && origin === self.location.origin && pathname === "/partager") return e.respondWith(recevoir(e.request));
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

// Une autre application partage vers Binome : tout reste sur l'appareil jusqu'à
// ce que l'humain choisisse le projet (src/partageRecu.ts, mêmes noms).
const PARTAGE = "binome-partage";

async function recevoir(demande) {
  let arrivee = "/?partage=1";
  try {
    const recu = await demande.formData();
    // Le partage d'avant n'a pas été pris : le nouveau le remplace.
    await caches.delete(PARTAGE);
    const c = await caches.open(PARTAGE);
    const fichiers = recu.getAll("fichiers").filter((f) => typeof f !== "string");
    for (const [i, f] of fichiers.entries()) {
      const headers = { "content-type": f.type, "x-nom": encodeURIComponent(f.name) };
      await c.put(`/partage/fichier/${i}`, new Response(f, { headers }));
    }
    const mot = (nom) => recu.get(nom) ?? "";
    // En dernier : il dit que le partage est entier.
    await c.put("/partage/texte", Response.json({ titre: mot("titre"), texte: mot("texte"), lien: mot("lien") }));
  } catch {
    await caches.delete(PARTAGE);
    arrivee = "/?partage=rate";
  }
  return Response.redirect(new URL(arrivee, self.location.origin).href, 303);
}

// Le moteur prévient, Binome fermé (docs/sonner.md). Le navigateur a déchiffré.
// Toujours une notification : Safari retire le droit à qui n'en montre pas.
self.addEventListener("push", (e) => {
  let recu = {};
  try {
    recu = e.data?.json() ?? {};
  } catch {
    // Illisible : on dit au moins que quelque chose attend.
  }
  const { titre = "Binome", texte = "Quelque chose t'attend.", etiquette, adresse = "/" } = recu;
  const options = { body: texte, tag: etiquette, data: adresse, icon: "/icone-192.png" };
  e.waitUntil(self.registration.showNotification(titre, options));
});

// Une notification touchée ramène à la page ouverte, qui va au bon endroit
// (src/App.tsx) ; sinon elle ouvre Binome.
self.addEventListener("notificationclick", (e) => {
  e.notification.close();
  const adresse = new URL(e.notification.data ?? "/", self.location.origin);
  const projet = (url) => new URL(url).searchParams.get("projet");
  e.waitUntil(
    self.clients.matchAll({ type: "window", includeUncontrolled: true }).then(async (pages) => {
      const page = pages.find((p) => projet(p.url) === projet(adresse)) ?? pages[0];
      if (!page) return self.clients.openWindow(adresse.href);
      page.postMessage({ aller: adresse.pathname + adresse.search });
      return page.focus();
    }),
  );
});
