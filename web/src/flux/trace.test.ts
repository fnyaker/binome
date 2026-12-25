// @vitest-environment node
import { describe, expect, it } from "vitest";

import type { Flux, Noeud, Sorte } from "./modele";
import { arrivee, boiteDe, chemin, libre, milieu, peutRelier, placeApres, placeSeule, sortieDe, sous } from "./trace";

const n = (id: string, x: number, y: number, sorte: Sorte = "agent"): Noeud => ({ id, sorte, nom: id, x, y, params: {} });
const f = (...noeuds: Noeud[]): Flux => ({ nom: "", description: "", noeuds, liens: [] });

describe("la place des étapes", () => {
  it("les ports sont sur les bords", () => {
    expect(boiteDe(n("a", 1, 2))).toEqual({ x: 1, y: 2, w: 220, h: 84 });
    expect(arrivee(n("a", 10, 20))).toEqual({ x: 10, y: 62 });
    expect(sortieDe(n("a", 10, 20, "depart"), "sortie")).toEqual({ x: 230, y: 62 });
    expect(sortieDe(n("a", 0, 0), "sortie")).toEqual({ x: 220, y: 28 });
    expect(sortieDe(n("a", 0, 0), "erreur")).toEqual({ x: 220, y: 56 });
    expect(sortieDe(n("a", 0, 0, "validation"), "erreur")).toEqual({ x: 220, y: 63 });
  });

  it("un lien va à droite, ou revient par-dessous", () => {
    expect(chemin({ x: 0, y: 0 }, { x: 100, y: 50 })).toBe("M0 0 C50 0 50 50 100 50");
    expect(chemin({ x: 0, y: 0 }, { x: 10, y: 50 })).toBe("M0 0 C30 0 -20 50 10 50");
    expect(milieu({ x: 0, y: 0 }, { x: 100, y: 50 })).toEqual({ x: 50, y: 25 });
    expect(chemin({ x: 200, y: 10 }, { x: 0, y: 30 })).toBe("M200 10 C240 10 240 114 200 114 L0 114 C-40 114 -40 30 0 30");
    expect(milieu({ x: 200, y: 10 }, { x: 0, y: 30 })).toEqual({ x: 100, y: 114 });
    expect(milieu({ x: 5, y: 0 }, { x: 5, y: 10 })).toEqual({ x: 5, y: 5 });
    expect(chemin({ x: 5, y: 0 }, { x: 5, y: 10 })).toBe("M5 0 C35 0 -25 10 5 10");
  });

  it("trouve l'étape sous le doigt, celle du dessus", () => {
    const l = [n("a", 0, 0), n("b", 100, 0)];
    expect(sous(l, { x: 150, y: 10 })?.id).toBe("b");
    expect(sous(l, { x: 0, y: 84 })?.id).toBe("a");
    expect(sous(l, { x: 320, y: 0 })?.id).toBe("b");
    for (const p of [{ x: -1, y: 0 }, { x: 321, y: 0 }, { x: 0, y: -1 }, { x: 0, y: 85 }]) expect(sous(l, p)).toBeNull();
    expect(sous(l, { x: -5, y: 90 }, 6)?.id).toBe("a");
    expect(sous(l, { x: 326, y: -6 }, 6)?.id).toBe("b");
  });

  it("pose la suite à droite, sans recouvrir", () => {
    const a = n("a", 0, 0);
    expect(placeApres(f(a), a, "sortie")).toEqual({ x: 300, y: 0 });
    expect(placeApres(f(a), a, "erreur")).toEqual({ x: 300, y: 128 });
    expect(placeApres(f(a, n("b", 300, 0)), a, "sortie")).toEqual({ x: 300, y: 128 });
    const c = n("c", 0, 0, "condition");
    expect([placeApres(f(c), c, "oui").y, placeApres(f(c), c, "non").y]).toEqual([-64, 64]);
    const v = n("v", 0, 0, "validation");
    expect(["accepte", "refuse", "erreur"].map((s) => placeApres(f(v), v, s).y)).toEqual([-128, 0, 128]);
  });

  it("deux étapes côte à côte ne se gênent pas", () => {
    expect(libre([n("a", 0, 0)], { x: 220, y: 0 })).toEqual({ x: 220, y: 0 });
    expect(libre([n("a", 0, 0)], { x: 219, y: 0 })).toEqual({ x: 219, y: 128 });
    expect(libre([n("a", 0, 0)], { x: 0, y: 84 })).toEqual({ x: 0, y: 84 });
    const p = { x: 0, y: 83 };
    expect(libre([n("a", 0, 0)], p)).toEqual({ x: 0, y: 211 });
    expect(p).toEqual({ x: 0, y: 83 });
  });

  it("une étape sans lien se met au bout, en haut", () => {
    expect(placeSeule(f())).toEqual({ x: 0, y: 0 });
    expect(placeSeule(f(n("a", 0, 40), n("b", 300, 90)))).toEqual({ x: 600, y: 40 });
  });

  it("rien ne revient au départ, ni à soi-même", () => {
    const [d, a, b] = [n("d", 0, 0, "depart"), n("a", 0, 0), n("b", 0, 0)];
    expect([peutRelier(d, a), peutRelier(a, b), peutRelier(a, d), peutRelier(a, a)]).toEqual([true, true, false, false]);
  });
});
