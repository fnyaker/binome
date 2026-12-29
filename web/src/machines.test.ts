import { afterEach, describe, expect, it, vi } from "vitest";

import { type ArretMachine, type Machine, api } from "./api";
import { arrivee, commandesPc, details, garder, sorte, vueArret } from "./machines";

afterEach(() => vi.unstubAllGlobals());

const m = (id: string, reliee = true): Machine => ({
  id,
  nom: id,
  inscriteLe: "2026-12-28T10:00:00Z",
  vueLe: "2026-12-28T11:00:00Z",
  reliee,
  worker: false,
  moyens: { coeurs: 8, memoireMo: 16_384 },
  arret: null,
});

describe("les machines", () => {
  it("parlent à leurs routes", async () => {
    const appel = vi.fn(async (_u: string, _i: RequestInit) => Response.json({}));
    vi.stubGlobal("fetch", appel);
    await api.machines();
    await api.codeMachine(true);
    await api.retirerMachine("m1");
    await api.eteindreMachine("m1", true);
    await api.garderMachine("m1");
    expect(appel.mock.calls[1][1].body).toBe('{"worker":true}');
    expect(appel.mock.calls[3][1].body).toBe('{"forcer":true}');
    expect(appel.mock.calls.map(([u, i]) => [i.method, u])).toEqual([
      [undefined, "/api/machines"],
      ["POST", "/api/machines/code"],
      ["DELETE", "/api/machines/m1"],
      ["POST", "/api/machines/m1/arret"],
      ["DELETE", "/api/machines/m1/arret"],
    ]);
  });

  it("disent ce qu'elles offrent, et quand elles étaient là", () => {
    const midi = Date.parse("2026-12-28T12:00:00Z");
    const dit = (coeurs: number, memoireMo: number, reliee = true) => details({ ...m("a", reliee), moyens: { coeurs, memoireMo } }, midi);
    expect(dit(8, 16_384)).toBe("8 cœurs, 16 Go de mémoire");
    expect(dit(1, 512)).toBe("1 cœur, 512 Mo de mémoire");
    expect(dit(2, 1024)).toBe("2 cœurs, 1 Go de mémoire");
    expect(dit(2, 31_900, false)).toBe("2 cœurs, 31 Go de mémoire, vu il y a 1 h");
    // Un PC qui n'a pas su les lire.
    expect(dit(4, 0)).toBe("4 cœurs");
    expect(dit(0, 0)).toBe("");
    expect(dit(0, 0, false)).toBe("vu il y a 1 h");
  });

  it("portent leur nom : un PC, ou un worker", () => {
    expect(sorte(m("a"))).toBe("PC");
    expect(sorte({ ...m("a"), worker: true })).toBe("worker");
  });

  it("se relient par une commande qui dit les projets acceptés", () => {
    const code = { commande: "curl x", telecharge: true, processeur: "x86_64", invitation: "https://a.b#c", secondes: 900 };
    expect(commandesPc(code, true)).toEqual({ neuf: "curl x --projets tous", deja: "binome connecter 'https://a.b#c' --projets tous" });
    expect(commandesPc(code, false).neuf).toBe("curl x --projets aucun");
    // Un Binome qui n'est pas pour Linux ne s'envoie pas.
    expect(commandesPc({ ...code, telecharge: false }, false)).toEqual({ neuf: null, deja: "binome connecter 'https://a.b#c' --projets aucun" });
  });

  it("se reconnaissent à leur arrivée", () => {
    expect(arrivee([m("a")], [m("a"), m("b")])?.id).toBe("b");
    expect(arrivee([m("a")], [m("a")])).toBeNull();
    expect(arrivee([m("a"), m("b")], [m("a"), m("b")])).toBeNull();
    // Inscrite, mais déjà repartie.
    expect(arrivee([], [m("a", false)])).toBeNull();
    // Une ancienne qui revient n'est pas celle qu'on ajoute.
    expect(arrivee([m("a", false)], [m("a")])).toBeNull();
  });

  it("gardent leur ligne tant que rien ne change", () => {
    const [a, b] = [m("a"), m("b")];
    const apres = garder([a, b], [m("a"), m("b", false), m("c")]);
    expect(apres[0]).toBe(a);
    expect(apres.slice(1)).toEqual([m("b", false), m("c")]);
  });

  it("disent où en est leur arrêt", () => {
    const debut = "2026-12-28T12:00:00Z";
    const a: ArretMachine = { etape: { genre: "enCours" }, projet: "Site", faits: 1, total: 3, depuis: debut, restes: [] };
    const apres = (ms: number, autre: Partial<ArretMachine> = {}) => vueArret({ ...a, ...autre }, "PC", Date.parse(debut) + ms);
    expect(apres(14_999)).toEqual({ texte: "Dernier envoi du projet « Site » (2 sur 3)…", bloque: false, forcer: false, pret: false, restes: [] });
    // Un envoi qui traîne : on peut s'en passer.
    expect(apres(15_000)).toMatchObject({ texte: "Dernier envoi du projet « Site » (2 sur 3), depuis 15 s…", forcer: true });
    expect(apres(0, { faits: 0, total: 1 }).texte).toBe("Dernier envoi du projet « Site »…");
    expect(apres(0, { projet: null }).texte).toBe("Arrêt de ce qui y tourne…");
    expect(apres(0, { etape: { genre: "bloque", raison: "non" } })).toMatchObject({
      texte: "Dernier envoi du projet « Site » (2 sur 3) bloqué : non",
      bloque: true,
      forcer: true,
      pret: false,
    });
    const reste = (fichiers: string[], nombre: number) => ({ projet: "Site", raison: "trop gros", fichiers, nombre });
    const restes = [reste(["a", "b"], 2), reste(["a"], 2), reste(["a"], 3), reste([], 0)];
    expect(apres(99_999, { etape: { genre: "pret" }, restes })).toEqual({
      texte: "Tu peux éteindre ce PC.",
      bloque: false,
      forcer: false,
      pret: true,
      restes: ["Site : trop gros (a, b).", "Site : trop gros (a et 1 autre).", "Site : trop gros (a et 2 autres).", "Site : trop gros."],
    });
  });
});
