// Les droits d'une carte vus de l'interface (docs/cartes.md § 6).

import { describe, expect, it } from "vitest";

import { type ModeReseau, libelleReseau, manifesteDe, modeCanevas, MODES_RESEAU_CARTES } from "./droits";

describe("le réseau des cartes d'un canevas", () => {
  const canvases = (modes: Record<string, ModeReseau | undefined>) => ({
    root: { name: "P", parent: null, cardNetwork: modes.root },
    a: { name: "A", parent: "root", cardNetwork: modes.a },
    b: { name: "B", parent: "a", cardNetwork: modes.b },
  });

  it("vient du canevas, sinon de ses parents, sinon du défaut", () => {
    expect(modeCanevas(canvases({ b: "none", root: "all" }), "b", "ask")).toBe("none");
    expect(modeCanevas(canvases({ root: "all" }), "b", "ask")).toBe("all");
    expect(modeCanevas(canvases({ a: "none" }), "b", "all")).toBe("none");
    expect(modeCanevas(canvases({}), "b", "all")).toBe("all");
    expect(modeCanevas(canvases({}), "inconnu", "ask")).toBe("ask");
  });

  it("une valeur inconnue ou une boucle ne comptent pas", () => {
    const boucle = {
      a: { name: "A", parent: "b", cardNetwork: "tout" as ModeReseau },
      b: { name: "B", parent: "a" },
    };
    expect(modeCanevas(boucle, "a", "none")).toBe("none");
  });

  it("se choisit parmi trois modes, ou s'hérite", () => {
    expect(MODES_RESEAU_CARTES.map((m) => m.valeur)).toEqual(["ask", "all", "none"]);
  });
});

describe("l'en-tête d'une carte", () => {
  it("dit où en est son réseau", () => {
    expect(libelleReseau({ sorte: "aucun", origines: [] })).toBeNull();
    expect(libelleReseau({ sorte: "demande", origines: ["https://a.fr"] })).toBe("Réseau demandé");
    expect(libelleReseau({ sorte: "accorde", origines: ["*"] })).toBe("Réseau accordé");
    expect(libelleReseau({ sorte: "refuse", origines: ["*"] })).toBe("Réseau refusé");
    expect(libelleReseau({ sorte: "libre", origines: ["*"] })).toBe("Réseau libre");
    expect(libelleReseau({ sorte: "ferme", origines: [] })).toBe("Réseau fermé");
    expect(libelleReseau({ sorte: "autre", origines: [] })).toBeNull();
  });

  it("lit le manifeste d'un élément, même mal formé", () => {
    expect(manifesteDe({ manifeste: { lit: ["a", 3], modifie: ["b"], reseau: ["https://a.fr"], bibliotheques: ["d3"], tunnels: { ecran: "complet", "projet/son": "direct" } } })).toEqual({
      lit: ["a"],
      modifie: ["b"],
      reseau: ["https://a.fr"],
      bibliotheques: ["d3"],
      tunnels: ["ecran", "projet/son"],
    });
    const vide = { lit: [], modifie: [], reseau: [], bibliotheques: [], tunnels: [] };
    expect(manifesteDe({})).toEqual(vide);
    expect(manifesteDe({ manifeste: "x" })).toEqual(vide);
    expect(manifesteDe({ manifeste: null })).toEqual(vide);
    expect(manifesteDe({ manifeste: { lit: "a" } })).toEqual(vide);
  });
});
