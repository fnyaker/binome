import { describe, expect, it } from "vitest";

import type { ElementJSON } from "../schema";
import { iconeDe, listeCartes, nommer, voisines } from "./liste";

const el = (p: Partial<ElementJSON>): ElementJSON => ({ canvas: "root", kind: "note", x: 0, y: 0, w: 100, h: 100, text: "", ...p });

describe("la liste des cartes d'un canevas", () => {
  it("se lit de haut en bas, puis de gauche à droite, et laisse les autres canevas", () => {
    const l = listeCartes(
      {
        bas: el({ y: 500, text: "Bas" }),
        droite: el({ x: 300, text: "Droite" }),
        gauche: el({ x: 10, text: "Gauche" }),
        ailleurs: el({ canvas: "autre", text: "Ailleurs" }),
      },
      "root",
    );
    expect(l.map((c) => c.id)).toEqual(["gauche", "droite", "bas"]);
  });

  it("deux éléments au même endroit gardent toujours le même ordre", () => {
    expect(listeCartes({ b: el({}), a: el({}) }, "root").map((c) => c.id)).toEqual(["a", "b"]);
    expect(listeCartes({ a: el({}), b: el({}) }, "root").map((c) => c.id)).toEqual(["a", "b"]);
  });

  it("donne le titre et le type de chacun", () => {
    const l = listeCartes(
      {
        a: el({ y: 1, text: "\n  Première ligne \nla suite" }),
        b: el({ y: 2, kind: "carte", text: "Kanban" }),
        c: el({ y: 3, kind: "carte", text: "Site", manifeste: { apercu: "montrer" } }),
        n: el({ y: 3.5, kind: "carte", text: "Web", manifeste: { navigateur: true } }),
        hu: el({ y: 3.6, kind: "carte", text: "Bureau", manifeste: { backend: { hublot: {} } } }),
        o: el({ y: 3.7, kind: "carte", text: "Code", manifeste: { code: true } }),
        p: el({ y: 3.8, kind: "carte", text: "plan.pdf", manifeste: { fichier: true } }),
        s: el({ y: 3.9, kind: "carte", text: "Chercher", manifeste: { connaissances: true } }),
        u: el({ y: 3.92, kind: "carte", text: "Façons de faire", manifeste: { methodes: true } }),
        w: el({ y: 3.93, kind: "carte", text: "Quel prix ?", manifeste: { recherche: true } }),
        t: el({ y: 3.95, kind: "carte", text: "Plan", manifeste: { croquis: true } }),
        i: el({ y: 3.97, kind: "carte", text: "Affiche", manifeste: { image: true } }),
        m: el({ y: 3.5, kind: "carte", text: "Mes flux", manifeste: { editeurFlux: true } }),
        q: el({ y: 3.5, kind: "carte", text: "Équipe", manifeste: { equipe: true } }),
        r: el({ y: 3.6, kind: "carte", text: "Choisir", manifeste: { tournoi: true } }),
        v: el({ y: 3.95, kind: "carte", text: "Vérifier", manifeste: { qualite: true } }),
        d: el({ y: 4, kind: "portal", text: "Étude", target: "sous" }),
        e: el({ y: 5, text: "  \n " }),
        f: el({ y: 6, kind: "inconnu", text: "Autre" }),
      },
      "root",
    );
    expect(l).toEqual([
      { id: "a", icone: "note", titre: "Première ligne", type: "Note", canevas: undefined },
      { id: "b", icone: "carte", titre: "Kanban", type: "Carte", canevas: undefined },
      { id: "c", icone: "ecran", titre: "Site", type: "Aperçu", canevas: undefined },
      { id: "m", icone: "flux", titre: "Mes flux", type: "Flux", canevas: undefined },
      { id: "n", icone: "reseau", titre: "Web", type: "Navigateur", canevas: undefined },
      { id: "q", icone: "equipe", titre: "Équipe", type: "Équipe", canevas: undefined },
      { id: "hu", icone: "hublot", titre: "Bureau", type: "Hublot", canevas: undefined },
      { id: "r", icone: "tournoi", titre: "Choisir", type: "Tournoi", canevas: undefined },
      { id: "o", icone: "code", titre: "Code", type: "Code", canevas: undefined },
      { id: "p", icone: "document", titre: "plan.pdf", type: "Fichier", canevas: undefined },
      { id: "s", icone: "livre", titre: "Chercher", type: "Connaissances", canevas: undefined },
      { id: "u", icone: "journal", titre: "Façons de faire", type: "Méthodes", canevas: undefined },
      { id: "w", icone: "recherche", titre: "Quel prix ?", type: "Recherche", canevas: undefined },
      { id: "t", icone: "crayon", titre: "Plan", type: "Croquis", canevas: undefined },
      { id: "v", icone: "coche", titre: "Vérifier", type: "Qualité", canevas: undefined },
      { id: "i", icone: "image", titre: "Affiche", type: "Image", canevas: undefined },
      { id: "d", icone: "sousCanevas", titre: "Étude", type: "Sous-canevas", canevas: "sous" },
      { id: "e", icone: "note", titre: "Sans titre", type: "Note", canevas: undefined },
      { id: "f", icone: "note", titre: "Autre", type: "Note", canevas: undefined },
    ]);
  });
});

describe("les cadres dans la liste", () => {
  const elements = {
    c: el({ kind: "cadre", w: 400, h: 400, text: "Tri" }),
    loin: el({ x: 900, text: "Loin" }),
    b: el({ x: 200, y: 60, cadre: "c", text: "B" }),
    a: el({ x: 20, y: 60, cadre: "c" }),
  };
  const plie = { ...elements, c: { ...elements.c, plie: true } };
  const vu = (e: typeof elements, tout?: boolean) => listeCartes(e, "root", tout).map((c) => [c.id, c.cadre, c.dedans]);

  it("un cadre, puis ses cartes ; plié, il les cache et dit combien", () => {
    expect(vu(elements)).toEqual([
      ["c", { plie: false, nombre: 2 }, undefined], ["a", undefined, true], ["b", undefined, true], ["loin", undefined, undefined],
    ]);
    expect(vu(plie)).toEqual([["c", { plie: true, nombre: 2 }, undefined], ["loin", undefined, undefined]]);
    expect(vu(plie, true).map(([id]) => id)).toEqual(["c", "a", "b", "loin"]);
    expect(listeCartes(elements, "root")[0]).toMatchObject({ icone: "cadre", type: "Cadre", titre: "Tri" });
    expect(voisines(listeCartes(elements, "root"), "a")).toEqual({ precedente: null, suivante: "b", rang: 1, total: 3 });
  });

  it("chaque élément a un nom pour les lecteurs d'écran", () => {
    expect(["c", "a", "loin"].map((id) => nommer(elements, id))).toEqual([
      "Cadre : Tri, 2 éléments", "Note : Sans titre, dans le cadre Tri", "Note : Loin",
    ]);
    expect(nommer(plie, "c")).toBe("Cadre : Tri, 2 éléments, plié");
    const { a: _, ...seul } = plie;
    expect(nommer(seul, "c")).toBe("Cadre : Tri, 1 élément, plié");
    expect(nommer({ ...seul, c: elements.c }, "c")).toBe("Cadre : Tri, 1 élément");
  });
});

describe("précédente et suivante", () => {
  const l = listeCartes(
    { a: el({ y: 1 }), p: el({ y: 2, kind: "portal", target: "sous" }), b: el({ y: 3 }), c: el({ y: 4 }) },
    "root",
  );

  it("saute les sous-canevas, qui s'ouvrent autrement", () => {
    expect(voisines(l, "a")).toEqual({ precedente: null, suivante: "b", rang: 1, total: 3 });
    expect(voisines(l, "b")).toEqual({ precedente: "a", suivante: "c", rang: 2, total: 3 });
    expect(voisines(l, "c")).toEqual({ precedente: "b", suivante: null, rang: 3, total: 3 });
  });

  it("une carte disparue n'a pas de voisines", () => {
    expect(voisines(l, "x")).toBeNull();
  });
});

describe("l'icône d'une carte", () => {
  it("est celle d'un terminal pour une carte Terminal, qui se dit telle", () => {
    const t = el({ kind: "carte", text: "Shell", manifeste: { terminal: true } });
    expect(listeCartes({ t }, "root")[0]).toMatchObject({ icone: "terminal", type: "Terminal" });
  });

  it("est celle de son modèle, sinon celle d'une carte", () => {
    const modele = { id: "kanban", niveau: "livre", version: 1, params: {} } as never;
    expect(iconeDe({ kind: "carte", modele })).toBe("colonnes");
    expect(iconeDe({ kind: "carte", modele: { id: "x", niveau: "projet", version: 1, params: {} } as never })).toBe("carte");
    expect(iconeDe({ kind: "carte" })).toBe("carte");
  });
});
