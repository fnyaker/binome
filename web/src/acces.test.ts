import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { adieu, associer, doitAssocier, manque, grouper, jetonRefuse, lireCode, nomAppareil, nomPropose,
  nouveau, vuIlYA } from "./acces";
import { api, sessionToken } from "./api";

beforeEach(() => {
  sessionStorage.clear();
  localStorage.clear();
  history.replaceState(null, "", "/");
});
afterEach(() => vi.unstubAllGlobals());

const loin = { protocol: "https:" } as Location;
const pc = { protocol: "http:" } as Location;

describe("le code d'association", () => {
  it("se lit dans l'adresse du QR et s'en efface", () => {
    history.replaceState(null, "", "/?x=1#associer=AB23CD45EF");
    expect(lireCode()).toBe("AB23CD45EF");
    expect(location.hash).toBe("");
    expect(location.search).toBe("?x=1");
    expect(lireCode()).toBeNull();
    history.replaceState(null, "", "/#token=abc");
    expect(lireCode()).toBeNull();
    expect(location.hash).toBe("#token=abc");
    for (const autre of ["#x#associer=ABC", "#associer=ABC&x"]) {
      history.replaceState(null, "", `/${autre}`);
      expect(lireCode()).toBeNull();
    }
  });

  it("se montre en deux groupes", () => {
    expect(grouper("AB23CD45EF")).toBe("AB23C D45EF");
  });
});

describe("l'appareil", () => {
  it("s'associe seulement au loin, sans jeton ou avec un code", () => {
    expect(doitAssocier(pc, null, "")).toBe(false);
    expect(doitAssocier(pc, "C", "")).toBe(false);
    expect(doitAssocier(loin, null, "")).toBe(true);
    expect(doitAssocier(loin, null, "j")).toBe(false);
    expect(doitAssocier(loin, "C", "j")).toBe(true);
  });

  it("dont le jeton est refusé revient à l'association", () => {
    expect(jetonRefuse(loin, new Error("401 jeton de session manquant"))).toBe(true);
    expect(jetonRefuse(pc, new Error("401 jeton"))).toBe(false);
    expect(jetonRefuse(loin, new Error("500 a 401"))).toBe(false);
    expect(jetonRefuse(loin, "x")).toBe(false);
  });

  it("propose son nom", () => {
    for (const [ua, nom] of [
      ["Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X)", "iPhone"],
      ["Mozilla/5.0 (iPad; CPU OS 18_0 like Mac OS X)", "iPad"],
      ["Mozilla/5.0 (Linux; Android 16; Pixel) Mobile", "Téléphone Android"],
      ["Mozilla/5.0 (Linux; Android 16; Tab)", "Tablette Android"],
      ["Mozilla/5.0 (Macintosh; Intel Mac OS X)", "Mac"],
      ["Mozilla/5.0 (Windows NT 10.0)", "PC Windows"],
      ["Mozilla/5.0 (X11; Linux x86_64)", "PC Linux"],
      ["autre", "Appareil"],
    ])
      expect(nomAppareil(ua)).toBe(nom);
  });

  it("garde son jeton dans son navigateur, pas dans l'onglet", async () => {
    const appel = vi.fn(async () => Response.json({ jeton: "j1", nom: "iPhone" }));
    vi.stubGlobal("fetch", appel);
    await associer(" ab23c d45ef", "iPhone", "Léa ");
    expect(localStorage.getItem("binome.name")).toBe("Léa");
    expect(appel).toHaveBeenCalledWith("/api/associer", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ code: " ab23c d45ef", nom: "iPhone", personne: "Léa " }),
    });
    expect(sessionToken(loin)).toBe("j1");
    expect(sessionToken(pc)).toBe("");
    expect(sessionStorage.length).toBe(0);
  });

  it("dit pourquoi l'association échoue", async () => {
    vi.stubGlobal("fetch", async () => new Response("Ce code n'est plus valable.", { status: 400 }));
    await expect(associer("x", "y", "Léa")).rejects.toThrow(/^Ce code n'est plus valable\.$/);
    expect(localStorage.length).toBe(0);
    vi.stubGlobal("fetch", async () => Promise.reject(new TypeError("Failed to fetch")));
    await expect(associer("x", "y", "Léa")).rejects.toThrow(/^Binome ne répond pas : vérifie qu'il tourne/);
  });
});

describe("la rubrique du PC", () => {
  it("parle aux routes de l'accès", async () => {
    const appel = vi.fn(async (_u: string, _i: RequestInit) => Response.json({}));
    vi.stubGlobal("fetch", appel);
    const r = { actif: true, mode: "tailscale" as const, nom: "pc", apercus: 1 };
    await api.acces();
    await api.reglerAcces(r);
    await api.codeAcces(false);
    await api.codeAcces(true);
    await api.permettreAppareil("a1", { reglages: true });
    await api.permettreAppareil("a1", { terminal: false });
    await api.permettreAppareil("a1", { proprietaire: true });
    await api.retirerAppareil("a1");
    expect(appel.mock.calls.map(([u, i]) => [i.method, u, i.body])).toEqual([
      [undefined, "/api/acces", undefined],
      ["PUT", "/api/acces", JSON.stringify(r)],
      ["POST", "/api/acces/code", '{"proprietaire":false}'],
      ["POST", "/api/acces/code", '{"proprietaire":true}'],
      ["PUT", "/api/acces/appareils/a1", '{"reglages":true}'],
      ["PUT", "/api/acces/appareils/a1", '{"terminal":false}'],
      ["PUT", "/api/acces/appareils/a1", '{"proprietaire":true}'],
      ["DELETE", "/api/acces/appareils/a1", undefined],
    ]);
  });

  const etat = {
    adresses: ["192.168.1.20", "10.0.0.2"],
    tailscale: { installe: true, nom: "pc.x.ts.net", commandes: [] },
    reglages: { actif: false, mode: "tailscale" as const, nom: "", apercus: 3 },
  };
  it("propose le nom trouvé, sauf si l'humain en a mis un", () => {
    expect(nomPropose(etat, "tailscale")).toBe("pc.x.ts.net");
    expect(nomPropose(etat, "certificat")).toBe("192.168.1.20");
    const regle = { ...etat, reglages: { ...etat.reglages, nom: "autre.ts.net" } };
    expect(nomPropose(regle, "tailscale")).toBe("autre.ts.net");
    expect(nomPropose(regle, "certificat")).toBe("192.168.1.20");
    const rien = { ...etat, adresses: [], tailscale: { ...etat.tailscale, nom: null } };
    expect(nomPropose(rien, "tailscale")).toBe("");
    expect(nomPropose(rien, "certificat")).toBe("");
  });

  it("dit ce qui manque à Tailscale", () => {
    const t = etat.tailscale;
    expect(manque({ ...t, installe: false, nom: null })).toBe("installer");
    expect(manque({ ...t, nom: null })).toBe("connecter");
    expect(manque(t)).toBeNull();
  });

  it("reconnaît l'appareil qui vient d'être associé", () => {
    const a = (id: string) => ({ id, nom: id, personne: "", associeLe: "", vuLe: null, reglages: false, terminal: false, proprietaire: false, cetAppareil: false });
    expect(nouveau([a("x")], [a("x"), a("y")])).toEqual(a("y"));
    expect(nouveau([a("x"), a("y")], [a("x")])).toBeNull();
  });

  it("dit ce que l'on perd en se retirant soi-même, et comment revenir", () => {
    const a = (id: string, proprietaire = true) => ({ id, proprietaire });
    const seul = [a("moi"), a("invité", false)];
    expect(adieu("droit", "moi", seul)).toMatch(/^Cet appareil ne pourra plus .* C'est le seul appareil à toi : .*--associer/);
    expect(adieu("retrait", "moi", seul)).toMatch(/^Cet appareil n'entrera plus dans Binome.* C'est le seul/);
    const deux = [...seul, a("autre")];
    expect(adieu("droit", "moi", deux)).toMatch(/Un autre appareil à toi/);
    expect(adieu("retrait", "moi", deux)).not.toMatch(/seul/);
  });

  it("dit quand un appareil a servi", () => {
    const m = Date.parse("2026-12-22T12:00:00Z");
    expect(vuIlYA(null, m)).toBe("jamais vu");
    expect(vuIlYA("2026-12-22T11:59:10Z", m)).toBe("vu à l'instant");
    expect(vuIlYA("2026-12-22T11:59:00Z", m)).toBe("vu il y a 1 min");
    expect(vuIlYA("2026-12-22T11:58:00Z", m)).toBe("vu il y a 2 min");
    expect(vuIlYA("2026-12-22T11:00:00Z", m)).toBe("vu il y a 1 h");
    expect(vuIlYA("2026-12-21T12:00:00Z", m)).toBe("vu il y a 1 j");
    expect(vuIlYA("2026-12-12T11:00:00Z", m)).toBe("vu il y a 10 j");
  });
});
