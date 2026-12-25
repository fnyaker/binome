// @vitest-environment node
import { describe, expect, it } from "vitest";

import type { Flux, Noeud, Sorte } from "./modele";
import { arrivee, boiteDe, cadre, chemin, libre, milieu, montrerEtape, peutRelier, placeApres, placeSeule, sortieDe, sous, tracer, trajet } from "./trace";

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
    expect(chemin(tracer({ x: 0, y: 0 }, { x: 100, y: 50 }))).toBe("M0 0 C50 0 50 50 100 50");
    expect(chemin(tracer({ x: 0, y: 0 }, { x: 10, y: 50 }))).toBe("M0 0 C30 0 -20 50 10 50");
    expect(milieu(tracer({ x: 0, y: 0 }, { x: 100, y: 50 }))).toEqual({ x: 50, y: 25 });
    expect(chemin(tracer({ x: 200, y: 10 }, { x: 0, y: 30 }))).toBe("M200 10 C240 10 240 114 200 114 L0 114 C-40 114 -40 30 0 30");
    expect(milieu(tracer({ x: 200, y: 10 }, { x: 0, y: 30 }))).toEqual({ x: 100, y: 114 });
    expect(milieu(tracer({ x: 5, y: 0 }, { x: 5, y: 10 }))).toEqual({ x: 5, y: 5 });
    expect(chemin(tracer({ x: 5, y: 0 }, { x: 5, y: 10 }))).toBe("M5 0 C35 0 -25 10 5 10");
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
    expect(libre([n("a", 0, 500)], { x: 0, y: 460 })).toEqual({ x: 0, y: 588 });
    expect(libre([n("a", 0, 500)], { x: 0, y: 0 })).toEqual({ x: 0, y: 0 });
    expect(placeSeule(f(n("a", 0, 40), n("b", 300, 90)))).toEqual({ x: 600, y: 40 });
  });

  it("rien ne revient au départ, ni à soi-même", () => {
    const [d, a, b] = [n("d", 0, 0, "depart"), n("a", 0, 0), n("b", 0, 0)];
    expect([peutRelier(d, a), peutRelier(a, b), peutRelier(a, d), peutRelier(a, a)]).toEqual([true, true, false, false]);
  });
});

describe("ce que montre le dessin", () => {
  it("tout, tant que cela reste lisible", () => {
    const l = [{ x: 0, y: 0 }, { x: 300, y: 0 }];
    // 520 de large, 84 de haut, dans 800 par 400.
    expect(cadre(l, 800, 400)).toEqual({ z: 1, x: 140, y: 158 });
  });
  it("sinon le début, à une taille lisible", () => {
    const l = [{ x: 100, y: 0 }, { x: 3000, y: 200 }];
    const c = cadre(l, 800, 400);
    expect(c.z).toBe(0.7);
    expect(c.x).toBeCloseTo(16 - 100 * 0.7);
    // Centré en hauteur : la boîte va de 0 à 284.
    expect(c.y).toBeCloseTo((400 - 284 * 0.7) / 2);
  });
  it("amène une étape hors de vue, sans changer l'échelle", () => {
    const c = { x: 0, y: 0, z: 0.5 };
    expect(montrerEtape(c, { x: 40, y: 40 }, 800, 400)).toEqual(c);
    expect(montrerEtape(c, { x: 1600, y: 40 }, 800, 400)).toEqual({ x: 800 - 16 - 910, y: 0, z: 0.5 });
    expect(montrerEtape(c, { x: -100, y: -100 }, 800, 400)).toEqual({ x: 66, y: 66, z: 0.5 });
    expect(montrerEtape(c, { x: 40, y: 1000 }, 800, 400)).toEqual({ x: 0, y: 400 - 16 - 542, z: 0.5 });
    // D'une vue déjà décalée.
    expect(montrerEtape({ x: 30, y: 20, z: 1 }, { x: 700, y: 390 }, 800, 400)).toEqual({ x: 800 - 16 - 920, y: 400 - 16 - 474, z: 1 });
    // Plus étroit que l'étape : son début.
    expect(montrerEtape({ x: 0, y: 0, z: 1 }, { x: 500, y: 20 }, 100, 400).x).toBe(16 - 500);
  });
});

describe("un lien contourne les étapes", () => {
  const [a, b, c] = [n("a", 0, 0), n("b", 300, 0), n("c", 600, 0)];
  it("droit vers la voisine, ou quand rien ne gêne", () => {
    expect(trajet([a, b, c], a, "sortie", b)).toEqual({ a: { x: 220, y: 28 }, b: { x: 300, y: 42 } });
    expect(trajet([a, { ...b, y: 200 }, c], a, "sortie", c).bas).toBeUndefined();
    expect(trajet([a, { ...b, y: -200 }, c], a, "sortie", c).bas).toBeUndefined();
  });
  it("une étape qui touche le chemin sans le couper ne gêne pas", () => {
    const vers = { ...c, y: 200 };
    // De (220, 28) à (600, 242).
    const avec = (x: number, y: number) => trajet([n("g", x, y)], a, "sortie", vers).bas !== undefined;
    expect([avec(0, 100), avec(1, 100), avec(600, 100), avec(599, 100)]).toEqual([false, true, false, true]);
    expect([avec(300, -56), avec(300, -55), avec(300, 242), avec(300, 241)]).toEqual([false, true, false, true]);
    // Il monte : les mêmes bornes, dans l'autre sens.
    expect(trajet([n("g", 300, 60)], { ...a, y: 200 }, "sortie", c).bas).toBe(60 + 84 + 22);
    // Il revient déjà par-dessous : rien de plus.
    expect(trajet([n("g", 300, 0)], c, "sortie", { ...a, y: 0 }).bas).toBe(126);
  });
  it("une courbe suit la distance, d'où qu'elle parte", () => {
    expect(chemin({ a: { x: 100, y: 0 }, b: { x: 300, y: 10 } })).toBe("M100 0 C200 0 200 10 300 10");
  });
  it("par-dessous celles du chemin", () => {
    expect(trajet([a, b, c], a, "sortie", c).bas).toBe(84 + 22);
    expect(trajet([a, b, { ...n("d", 560, 20) }, { ...c, x: 900 }], a, "sortie", { ...c, x: 900 }).bas).toBe(104 + 22);
  });
  it("et sous les étapes quand il revient en arrière", () => {
    expect(trajet([a, b, c], c, "sortie", a).bas).toBe(42 + 84);
  });
  it("se trace et se coupe en bas", () => {
    const t = { a: { x: 0, y: 10 }, b: { x: 500, y: 20 }, bas: 100 };
    expect(chemin(t)).toBe("M0 10 C40 10 40 100 80 100 L420 100 C460 100 460 20 500 20");
    expect(milieu(t)).toEqual({ x: 250, y: 100 });
  });
});
