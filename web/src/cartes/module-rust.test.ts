// Le module Rust d'une carte (docs/rust.md § 3) : un vrai module livré, puis un
// faux qui fait chaque demande que connaît la crate `binome`.

import { describe, expect, it, vi } from "vitest";

import { moduleLivre } from "../../essais/depot";
import { type HoteRust, type Instancier, chargerModule, creerRust } from "./module-rust";

const lireModule = (nom: string) => new Uint8Array(moduleLivre(nom));

const hote = () => ({
  journal: vi.fn(),
  etat: { lire: vi.fn((cle: string): unknown => (cle === "n" ? 3 : undefined)), ecrire: vi.fn(async () => {}) },
  parametres: { lire: vi.fn((): unknown => "été") },
  emettre: vi.fn(async () => {}),
  ecouter: vi.fn(async (_: string, _f: (d: unknown, e: unknown) => void) => {}),
  fichiers: {
    lire: vi.fn(async (chemin: string): Promise<unknown> => {
      if (chemin === "absent") throw new Error("Introuvable.");
      return chemin === "image" ? new ArrayBuffer(1) : "texte";
    }),
    ecrire: vi.fn(async () => {}),
  },
});

describe("un module livré", () => {
  it("rend ses fonctions, du JSON et des nombres", async () => {
    const m = await chargerModule(lireModule("rust"), hote());
    expect(Object.keys(m)).toEqual(["premiers"]);
    expect(m.premiers({ limite: 30 })).toEqual({ combien: 10, dernier: 29 });
    expect(m.premiers()).toEqual({ combien: 0, dernier: 0 });
    // Un usize n'a que 32 bits dans la page : 65 537 au carré n'y tient plus.
    expect(m.premiers({ limite: 1_000_000 })).toEqual({ combien: 78_498, dernier: 999_983 });
  });

  it("dit où il a paniqué, puis ne sert plus", async () => {
    const m = await chargerModule(lireModule("thermique"), hote());
    const plaque = { largeur: 100, hauteur: 50, epaisseur: 2, conductivite: 200, densite: 2700, capacite: 900, sources: [] };
    expect(m.preparer(plaque)).toEqual({ colonnes: 96, lignes: 48 });
    const t = m.avancer({ secondes: 0 });
    expect(t).toBeInstanceOf(Float32Array);
    expect([t.length, t[0]]).toEqual([96 * 48, 20]);
    const dit = /^Le module Rust s'est arrêté : « largeur » doit être un nombre positif \(lib\.rs:\d+\)\.$/;
    expect(() => m.preparer({ ...plaque, largeur: 0 })).toThrow(dit);
    expect(() => m.mesurer()).toThrow(dit);
  });
});

/** Un faux module : `faire` joue son code, avec de quoi demander à la page. */
function faux(faire: (demander: (d: number, a?: string, b?: string) => unknown, argument: string) => [number, Uint8Array] | number) {
  const recus: unknown[] = [];
  const lancer: Instancier = async (_, demander) => {
    const memory = new WebAssembly.Memory({ initial: 1, maximum: 4 });
    let longueur = 0;
    const ecrire = (o: Uint8Array) => {
      longueur = o.length;
      new Uint8Array(memory.buffer).set(o, 64);
    };
    const texte = (t: string, ou: number) => {
      const o = new TextEncoder().encode(t);
      new Uint8Array(memory.buffer).set(o, ou);
      return [ou, o.length] as const;
    };
    const lire = (n: number) => new TextDecoder().decode(new Uint8Array(memory.buffer, 64, n));
    return {
      memory,
      binome_place: (n) => {
        longueur = n;
        // La mémoire change d'adresse, comme quand le vrai module grandit.
        if (memory.buffer.byteLength < 131072) memory.grow(1);
        return 64;
      },
      binome_adresse: () => 64,
      binome_longueur: () => longueur,
      binome_noms: () => ecrire(new TextEncoder().encode('["agir"]')),
      binome_appeler: (nom) => {
        expect(lire(nom)).toBe("agir");
        const argument = lire(longueur).slice(4);
        recus.push(JSON.parse(argument));
        const r = faire((d, a = "", b = "") => {
          const n = demander(d, ...texte(a, 20000), ...texte(b, 30000));
          return n ? JSON.parse(lire(n)) : n;
        }, argument);
        if (typeof r === "number") return r;
        ecrire(r[1]);
        return r[0];
      },
    };
  };
  return { lancer, recus };
}

const rien: [number, Uint8Array] = [0, new TextEncoder().encode("null")];
const octets = new Uint8Array(0);

describe("ce qu'un module demande", () => {
  const jouer = async (h: HoteRust, ...demande: [number, string?, string?]) => {
    let rendu: unknown;
    let fait = false;
    const f = faux((demander) => {
      if (!fait) {
        fait = true;
        rendu = demander(...demande);
      }
      return rien;
    });
    const m = await chargerModule(octets, h, f.lancer);
    m.agir();
    await new Promise((ok) => setTimeout(ok));
    return { rendu, recus: f.recus.slice(1) };
  };

  it("un journal, l'état, un paramètre, le bus", async () => {
    const h = hote();
    await jouer(h, 0, "bonjour");
    expect(h.journal).toHaveBeenCalledWith("bonjour");
    expect((await jouer(h, 2, "n")).rendu).toBe(3);
    expect((await jouer(h, 2, "absente")).rendu).toBe(0);
    await jouer(h, 3, "clé", '{"a":1}');
    expect(h.etat.ecrire).toHaveBeenCalledWith("clé", { a: 1 });
    expect((await jouer(h, 4, "saison")).rendu).toBe("été");
    expect(h.parametres.lire).toHaveBeenCalledWith("saison");
    await jouer(h, 5, "a/b", "[2]");
    expect(h.emettre).toHaveBeenCalledWith("a/b", [2]);
    // Une demande d'une version plus récente ne casse rien.
    expect((await jouer(h, 99)).rendu).toBe(0);
  });

  it("un événement écouté appelle sa fonction", async () => {
    const h = hote();
    h.ecouter.mockImplementation(async (_, f) => f(1, { sujet: "a/b", donnees: 1 }));
    expect((await jouer(h, 6, "a/b", "agir")).recus).toEqual([{ sujet: "a/b", donnees: 1 }]);
    expect(h.ecouter.mock.calls[0][0]).toBe("a/b");
  });

  it("un fichier lu ou écrit revient à sa fonction, erreur comprise", async () => {
    const h = hote();
    expect((await jouer(h, 7, "notes.md", "agir")).recus).toEqual([{ chemin: "notes.md", contenu: "texte" }]);
    expect((await jouer(h, 7, "absent", "agir")).recus).toEqual([{ chemin: "absent", erreur: "Introuvable." }]);
    expect((await jouer(h, 7, "image", "agir")).recus).toEqual([{ chemin: "image", erreur: "Ce fichier n'est pas un texte." }]);
    expect((await jouer(h, 8, "b.txt", '["salut","agir"]')).recus).toEqual([{ chemin: "b.txt" }]);
    expect(h.fichiers.ecrire).toHaveBeenCalledWith("b.txt", "salut");
  });
});

describe("ce que rend une fonction", () => {
  const rendu = async (sorte: number, o: Uint8Array) =>
    (await chargerModule(octets, hote(), faux(() => [sorte, o]).lancer)).agir({ a: 1 });

  it("des tableaux de nombres, sans passer par du texte", async () => {
    expect(await rendu(1, new Uint8Array(new Float64Array([0.1, 2]).buffer))).toEqual(new Float64Array([0.1, 2]));
    expect(await rendu(2, new Uint8Array(new Float32Array([0.5]).buffer))).toEqual(new Float32Array([0.5]));
    expect(await rendu(3, new Uint8Array([1, 2]))).toEqual(new Uint8Array([1, 2]));
  });

  it("une fonction au nom accentué reçoit son argument entier", async () => {
    let recu: unknown;
    const memory = new WebAssembly.Memory({ initial: 1 });
    let longueur = 0;
    const ecrire = (t: string) => {
      const o = new TextEncoder().encode(t);
      longueur = o.length;
      new Uint8Array(memory.buffer).set(o, 8);
    };
    const m = await chargerModule(octets, hote(), async () => ({
      memory,
      binome_place: (n) => ((longueur = n), 8),
      binome_adresse: () => 8,
      binome_longueur: () => longueur,
      binome_noms: () => ecrire('["été"]'),
      binome_appeler: (nom) => {
        recu = JSON.parse(new TextDecoder().decode(new Uint8Array(memory.buffer, 8 + nom, longueur - nom)));
        ecrire('"ça va"');
        return 0;
      },
    }));
    expect(m["été"]({ a: "é" })).toBe("ça va");
    expect(recu).toEqual({ a: "é" });
  });

  it("un argument illisible, ou un arrêt sans message, se disent", async () => {
    const illisible = await chargerModule(octets, hote(), faux(() => 5).lancer);
    expect(() => illisible.agir()).toThrow("« agir » : l'argument ne se lit pas en JSON.");
    const casse = await chargerModule(octets, hote(), faux(() => { throw new Error("unreachable"); }).lancer);
    expect(() => casse.agir()).toThrow("Le module Rust s'est arrêté : unreachable.");
  });
});

describe("binome.rust()", () => {
  it("charge le module une seule fois", async () => {
    const lancer = vi.fn(faux(() => rien).lancer);
    const rust = creerRust({ module: btoa("\0asm") }, hote(), lancer);
    expect(lancer).not.toHaveBeenCalled();
    expect(await rust()).toBe(await rust());
    expect(lancer).toHaveBeenCalledTimes(1);
    expect(lancer.mock.calls[0][0]).toEqual(new Uint8Array([0, 97, 115, 109]));
  });

  it("un module manquant que l'en-tête dit déjà ne fait pas une erreur de plus", async () => {
    const attraper = vi.spyOn(Promise.prototype, "catch");
    const dit = creerRust({ raison: "Pas de Podman." }, hote())();
    const [apresRaison] = [attraper.mock.calls.length];
    const muet = creerRust(undefined, hote())();
    const apresMuet = attraper.mock.calls.length;
    attraper.mockRestore();
    await Promise.allSettled([dit, muet]);
    expect([apresRaison, apresMuet]).toEqual([1, 1]);
  });

  it("dit pourquoi il manque, et attend celui qui se compile", async () => {
    await expect(creerRust({ raison: "Pas de Podman." }, hote())()).rejects.toThrow("Pas de Podman.");
    await expect(creerRust(undefined, hote())()).rejects.toThrow("Cette carte n'a pas de module Rust.");
    await expect(creerRust({}, hote())()).rejects.toThrow("Cette carte n'a pas de module Rust.");
    const fini = vi.fn();
    void creerRust({ attente: true }, hote())().then(fini, fini);
    await new Promise((ok) => setTimeout(ok));
    expect(fini).not.toHaveBeenCalled();
  });
});
