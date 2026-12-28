// @vitest-environment node
import { readFileSync } from "node:fs";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { lireArrivee } from "./arrivee";
import { enregistrerServiceWorker } from "./pwa";

const lire = (f: string) => readFileSync(f, "utf8");

describe("l'enregistrement du service worker", () => {
  const register = vi.fn(async () => ({}));
  beforeEach(() => register.mockClear());

  it("se fait seulement dans une page sécurisée qui le permet", () => {
    enregistrerServiceWorker({ isSecureContext: true, navigator: { serviceWorker: { register } } });
    expect(register).toHaveBeenCalledExactlyOnceWith("/sw.js");
    enregistrerServiceWorker({ isSecureContext: false, navigator: { serviceWorker: { register } } });
    enregistrerServiceWorker({ isSecureContext: true, navigator: {} });
    expect(register).toHaveBeenCalledTimes(1);
  });

  it("un refus du navigateur n'empêche pas Binome de marcher", async () => {
    const refus = vi.fn(async () => Promise.reject(new Error("refusé")));
    await expect(
      enregistrerServiceWorker({ isSecureContext: true, navigator: { serviceWorker: { register: refus } } }),
    ).resolves.toBeUndefined();
    expect(refus).toHaveBeenCalled();
  });
});

describe("le manifeste", () => {
  const m = JSON.parse(lire("public/manifest.webmanifest"));
  const jetons = Object.fromEntries(
    [...lire("src/theme/jetons.css").matchAll(/--((?:encre|papier)-ground): (#\w+);/g)].map((x) => [x[1], x[2]]),
  );

  it("rend Binome installable, aux couleurs du thème Encre", () => {
    expect(m).toMatchObject({ name: "Binome", short_name: "Binome", start_url: "/", scope: "/", display: "standalone", lang: "fr" });
    expect(m.background_color).toBe(jetons["encre-ground"]);
    expect(m.theme_color).toBe(jetons["encre-ground"]);
  });

  it("ses icônes sont des PNG à la taille annoncée, dont une masquable", () => {
    const taille = (f: string) => {
      const b = readFileSync(`public${f}`);
      expect(b.subarray(1, 4).toString()).toBe("PNG");
      return `${b.readUInt32BE(16)}x${b.readUInt32BE(20)}`;
    };
    for (const i of m.icons) expect(taille(i.src)).toBe(i.sizes);
    expect(m.icons.map((i: { sizes: string; purpose: string }) => `${i.sizes} ${i.purpose}`)).toEqual([
      "192x192 any",
      "512x512 any",
      "512x512 maskable",
    ]);
    expect(taille("/apple-touch-icon.png")).toBe("180x180");
  });

  it("reçoit les partages là où le service worker les attend, et ses raccourcis mènent quelque part", () => {
    expect(m.share_target).toMatchObject({ action: "/partager", method: "POST", enctype: "multipart/form-data" });
    const { title, text, url, files } = m.share_target.params;
    expect([title, text, url, files[0].name]).toEqual(["titre", "texte", "lien", "fichiers"]);
    const menees = m.shortcuts.map((s: { url: string }) => lireArrivee(new URL(s.url, "http://pc").search).raccourci);
    expect(menees).toEqual(["dicter", "notifications"]);
  });

  it("la page le nomme, va sous les encoches et suit le clavier virtuel", () => {
    const html = lire("index.html");
    expect(html).toContain('rel="manifest" href="/manifest.webmanifest"');
    expect(html).toContain('rel="apple-touch-icon" href="/apple-touch-icon.png"');
    expect(html).toContain("viewport-fit=cover");
    expect(html).toContain("interactive-widget=resizes-content");
    expect(html).toContain(`content="${jetons["encre-ground"]}"`);
    expect(html).toContain(`content="${jetons["papier-ground"]}"`);
  });
});

// Le service worker est un script classique : on l'exécute avec un faux `self`.
describe("le service worker", () => {
  const reseau = vi.fn();
  const mis: string[] = [];
  const supprimes: string[] = [];
  let pages: { url: string; focus: () => void; postMessage: (m: unknown) => void }[] = [];
  const montrees: [string, NotificationOptions][] = [];
  let gardes: Map<string, Response>;
  let plein = false;
  const ouvertes: string[] = [];
  let ecoutes: Record<string, (e: unknown) => void>;
  const cache = {
    addAll: async (l: Request[]) => void mis.push(...l.map((r) => new URL(r.url).pathname)),
    match: async (p: string) => (mis.includes(p) ? `cache:${p}` : undefined),
    put: async (u: string, r: Response) => {
      if (plein) throw new Error("plus de place");
      gardes.set(u, r);
    },
  };
  const caches = {
    open: async () => cache,
    keys: async () => ["binome-injoignable-0", "binome-dictees", "binome-injoignable-1"],
    delete: async (n: string) => void supprimes.push(n),
    match: cache.match,
  };

  beforeEach(async () => {
    reseau.mockReset();
    [mis.length, supprimes.length, montrees.length, ouvertes.length] = [0, 0, 0, 0];
    gardes = new Map();
    plein = false;
    ecoutes = {};
    const self = {
      addEventListener: (n: string, f: (e: unknown) => void) => (ecoutes[n] = f),
      skipWaiting: async () => {},
      clients: { claim: async () => {}, matchAll: async () => pages, openWindow: async (u: string) => void ouvertes.push(u) },
      location: { origin: "http://pc" },
      registration: { showNotification: async (titre: string, o: NotificationOptions) => void montrees.push([titre, o]) },
    };
    const RequeteLocale = class extends Request {
      constructor(u: string, o?: RequestInit) {
        super(new URL(u, "http://pc"), o);
      }
    };
    new Function("self", "caches", "fetch", "Request", lire("public/sw.js"))(self, caches, reseau, RequeteLocale);
    const attendre = async (nom: string) => {
      let p: Promise<unknown> = Promise.resolve();
      ecoutes[nom]({ waitUntil: (x: Promise<unknown>) => (p = x) });
      await p;
    };
    await attendre("install");
    await attendre("activate");
  });

  /** Ce que répond le service worker ; `null` : il laisse faire le navigateur. */
  const demander = async (chemin: string, mode = "navigate", method = "GET") => {
    let r: Promise<unknown> | null = null;
    ecoutes.fetch({ request: { url: `http://pc${chemin}`, mode, method }, respondWith: (p: Promise<unknown>) => (r = p) });
    return r === null ? null : await r;
  };

  it("ne garde que la page « injoignable » et sa feuille de style, et jette ses vieux caches, pas les dictées en attente", () => {
    expect(mis).toEqual(["/injoignable.html", "/binome.css"]);
    expect(supprimes).toEqual(["binome-injoignable-0"]);
  });

  it("une notification touchée ramène à la page du projet, sinon à une autre, sinon ouvre Binome", async () => {
    const toucher = async (data?: string) => {
      let p: Promise<unknown> = Promise.resolve();
      const notification = { close: vi.fn(), data };
      ecoutes.notificationclick({ notification, waitUntil: (x: Promise<unknown>) => (p = x) });
      await p;
      expect(notification.close).toHaveBeenCalledOnce();
    };
    const page = (url: string) => ({ url, focus: vi.fn(), postMessage: vi.fn() });
    const [accueil, x] = [page("http://pc/"), page("http://pc/?projet=x#ici")];
    pages = [accueil, x];
    await toucher("/?projet=x&voir=message%3Am1");
    expect(x.focus).toHaveBeenCalledOnce();
    expect(x.postMessage).toHaveBeenCalledExactlyOnceWith({ aller: "/?projet=x&voir=message%3Am1" });
    await toucher("/?projet=y");
    expect(accueil.focus).toHaveBeenCalledOnce();
    expect(accueil.postMessage).toHaveBeenCalledExactlyOnceWith({ aller: "/?projet=y" });
    expect(ouvertes).toEqual([]);
    pages = [];
    await toucher("/?projet=x");
    await toucher();
    expect(ouvertes).toEqual(["http://pc/?projet=x", "http://pc/"]);
  });

  it("montre ce que le moteur envoie, et toujours quelque chose", async () => {
    const pousser = async (data: unknown) => {
      let p: Promise<unknown> = Promise.resolve();
      ecoutes.push({ data, waitUntil: (x: Promise<unknown>) => (p = x) });
      await p;
    };
    const recu = { titre: "Jeu", texte: "Ada attend.", etiquette: "e1", adresse: "/?projet=x" };
    await pousser({ json: () => recu });
    expect(montrees.pop()).toEqual(["Jeu", { body: "Ada attend.", tag: "e1", data: "/?projet=x", icon: "/icone-192.png" }]);
    const defaut = ["Binome", { body: "Quelque chose t'attend.", tag: undefined, data: "/", icon: "/icone-192.png" }];
    await pousser(null);
    expect(montrees.pop()).toEqual(defaut);
    await pousser({ json: () => JSON.parse("{") });
    expect(montrees.pop()).toEqual(defaut);
  });

  /** Une autre application partage ; rend l'adresse où l'on arrive. */
  const partager = async (f: () => FormData) => {
    let r: Promise<Response> | null = null;
    const request = { url: "http://pc/partager", mode: "navigate", method: "POST", formData: async () => f() };
    ecoutes.fetch({ request, respondWith: (p: Promise<Response>) => (r = p) });
    const reponse = (await r!) as Response;
    expect(reponse.status).toBe(303);
    return reponse.headers.get("location");
  };

  it("garde sur l'appareil ce qu'une autre application partage, sans rien envoyer", async () => {
    const f = new FormData();
    f.set("titre", "Un article");
    f.set("lien", "https://a.fr");
    f.append("fichiers", new File(["abc"], "été.png", { type: "image/png" }));
    f.append("fichiers", "pas un fichier");
    f.append("fichiers", new File(["d"], "b.txt", { type: "text/plain" }));
    expect(await partager(() => f)).toBe("http://pc/?partage=1");
    expect([...gardes.keys()]).toEqual(["/partage/fichier/0", "/partage/fichier/1", "/partage/texte"]);
    expect(await gardes.get("/partage/texte")!.json()).toEqual({ titre: "Un article", texte: "", lien: "https://a.fr" });
    const image = gardes.get("/partage/fichier/0")!;
    expect([image.headers.get("content-type"), decodeURIComponent(image.headers.get("x-nom")!)]).toEqual(["image/png", "été.png"]);
    expect(supprimes).toContain("binome-partage");
    expect(reseau).not.toHaveBeenCalled();
  });

  it("dit qu'un partage n'a pas pu être gardé, et n'en laisse rien", async () => {
    plein = true;
    expect(await partager(() => new FormData())).toBe("http://pc/?partage=rate");
    expect(supprimes.filter((n) => n === "binome-partage")).toHaveLength(2);
  });

  it("tant que le moteur répond, sert sa réponse, même une erreur à lui", async () => {
    for (const status of [200, 404, 500]) {
      reseau.mockResolvedValueOnce({ status });
      expect(await demander("/?projet=x")).toEqual({ status });
    }
    reseau.mockResolvedValueOnce({ status: 200 });
    expect(await demander("/binome.css", "no-cors")).toEqual({ status: 200 });
  });

  it("sans réseau, ou quand le relais ne joint plus le PC, montre la page « injoignable »", async () => {
    reseau.mockRejectedValueOnce(new TypeError("hors ligne"));
    expect(await demander("/?projet=x")).toBe("cache:/injoignable.html");
    for (const status of [502, 503, 504]) {
      reseau.mockResolvedValueOnce({ status });
      expect(await demander("/")).toBe("cache:/injoignable.html");
    }
    reseau.mockRejectedValueOnce(new TypeError("hors ligne"));
    expect(await demander("/binome.css", "no-cors")).toBe("cache:/binome.css");
  });

  it("ne touche ni aux API, ni aux données, ni aux scripts", async () => {
    expect(await demander("/api/projects", "cors")).toBeNull();
    expect(await demander("/api/projects/x/fichier", "navigate")).toBeNull();
    expect(await demander("/assets/index-1.js", "cors")).toBeNull();
    expect(await demander("/", "navigate", "POST")).toBeNull();
    expect(reseau).not.toHaveBeenCalled();
  });
});

describe("la page « injoignable »", () => {
  it("dit quoi faire et propose de réessayer, sans rien charger d'autre que le thème", () => {
    const html = lire("public/injoignable.html");
    expect(html).toContain("Le PC est injoignable");
    expect(html).toContain("Réessayer");
    expect([...html.matchAll(/(?:src|href)="([^"]*)"/g)].map((x) => x[1])).toEqual(["/binome.css", ""]);
  });
});
