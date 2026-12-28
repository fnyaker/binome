import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { aJoindre, assembler, jeterPartage, lirePartage } from "./partageRecu";

describe("le texte d'un partage", () => {
  it("dit chaque chose une fois, le titre puis le texte puis le lien", () => {
    expect(assembler({})).toBe("");
    expect(assembler({ titre: " Un article ", texte: "À lire", lien: "https://a.fr" })).toBe("Un article\nÀ lire\nhttps://a.fr");
    // Chrome sur Android met le lien dans le texte.
    expect(assembler({ titre: "Un article", texte: "https://a.fr", lien: "" })).toBe("Un article\nhttps://a.fr");
    expect(assembler({ titre: "Un article", texte: "Un article https://a.fr", lien: "https://a.fr" })).toBe("Un article https://a.fr");
    expect(assembler({ titre: "  ", texte: "x", lien: "x" })).toBe("x");
    expect(assembler({ texte: "Seul" })).toBe("Seul");
    expect(assembler({ titre: "x", texte: " x ", lien: "https://a.fr" })).toBe("x\nhttps://a.fr");
  });
});

describe("ce qui attend sur l'appareil", () => {
  let cache: Map<string, Response> | null;
  beforeEach(() => {
    cache = new Map();
    vi.stubGlobal("caches", {
      has: async (n: string) => n === "binome-partage" && cache !== null,
      open: async () => ({ match: async (u: string) => cache!.get(u)?.clone() }),
      delete: async (n: string) => n === "binome-partage" && ((cache = null), true),
    });
  });
  afterEach(() => vi.unstubAllGlobals());
  const texte = (t: object) => cache!.set("/partage/texte", Response.json(t));
  const fichier = (i: number, nom: string | null, type: string | null) => {
    const headers = new Headers(nom === null ? {} : { "x-nom": encodeURIComponent(nom) });
    if (type) headers.set("content-type", type);
    const r = new Response(new TextEncoder().encode("abc"), { headers });
    cache!.set(`/partage/fichier/${i}`, r);
  };

  it("se relit avec ses fichiers, leur nom et leur type", async () => {
    texte({ titre: "", texte: "Regarde", lien: "" });
    fichier(0, "été n°1.png", "image/png");
    fichier(1, null, null);
    const p = (await lirePartage())!;
    expect(p.texte).toBe("Regarde");
    expect(p.fichiers.map((f) => [f.name, f.type, f.size])).toEqual([["été n°1.png", "image/png", 3], ["", "", 3]]);
    expect(aJoindre()).toBeNull();
  });

  it("n'est rien s'il est vide, pas entier, jeté, ou si le navigateur ne garde rien", async () => {
    texte({ titre: " ", texte: "", lien: "" });
    expect(await lirePartage()).toBeNull();
    fichier(0, "a.png", "image/png");
    expect((await lirePartage())!.texte).toBe("");
    cache!.delete("/partage/texte");
    expect(await lirePartage()).toBeNull();
    texte({ texte: "x" });
    await jeterPartage();
    expect(cache).toBeNull();
    expect(await lirePartage()).toBeNull();
    Reflect.deleteProperty(globalThis, "caches");
    await jeterPartage();
    expect(await lirePartage()).toBeNull();
  });
});
