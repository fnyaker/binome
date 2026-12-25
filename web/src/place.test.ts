import { describe, expect, it } from "vitest";

import { chevauche, montrer, placeLibre, placesLibres } from "./place";

const b = (x: number, y: number, w = 100, h = 100) => ({ x, y, w, h });

describe("poser un élément sans couvrir les autres", () => {
  it("deux boîtes se touchent quand il y a moins que l'écart entre elles", () => {
    expect(chevauche(b(0, 0), b(50, 50), 0)).toBe(true);
    expect(chevauche(b(0, 0), b(100, 0), 0)).toBe(false);
    expect(chevauche(b(0, 0), b(0, 100), 0)).toBe(false);
    expect(chevauche(b(100, 0), b(0, 0), 0)).toBe(false);
    expect(chevauche(b(0, 100), b(0, 0), 0)).toBe(false);
    expect(chevauche(b(0, 0), b(110, 0), 20)).toBe(true);
    expect(chevauche(b(0, 0), b(120, 0), 20)).toBe(false);
  });

  it("garde la place voulue si elle est libre", () => {
    expect(placeLibre([], b(10, 20))).toEqual({ x: 10, y: 20 });
    expect(placeLibre([b(500, 500)], b(10, 20))).toEqual({ x: 10, y: 20 });
  });

  it("sinon prend la place libre la plus proche, à 24 px du voisin", () => {
    // Voulue un peu à droite du voisin : elle glisse à sa droite.
    expect(placeLibre([b(0, 0)], b(60, 0))).toEqual({ x: 124, y: 0 });
    expect(placeLibre([b(0, 0)], b(-60, 0))).toEqual({ x: -124, y: 0 });
    expect(placeLibre([b(0, 0)], b(0, 60))).toEqual({ x: 0, y: 124 });
    expect(placeLibre([b(0, 0)], b(0, -60))).toEqual({ x: 0, y: -124 });
  });

  it("ne tombe pas sur un second voisin", () => {
    const voisins = [b(0, 0), b(124, 0)];
    const p = placeLibre(voisins, b(60, 10));
    for (const v of voisins) expect(chevauche(b(p.x, p.y), v, 24)).toBe(false);
    expect(p).toEqual({ x: 60, y: 124 });
  });

  it("place plusieurs éléments à la suite, chacun à côté des précédents", () => {
    const l = placesLibres([], b(0, 0), 3);
    expect(l).toHaveLength(3);
    expect(l[0]).toEqual({ x: 0, y: 0 });
    for (const [i, p] of l.entries())
      for (const q of l.slice(0, i)) expect(chevauche(b(p.x, p.y), b(q.x, q.y), 24)).toBe(false);
    expect(placesLibres([], b(0, 0), 0)).toEqual([]);
  });

  it("reste rapide sur un canevas très chargé", () => {
    const voisins = Array.from({ length: 900 }, (_, i) => b((i % 30) * 110, Math.floor(i / 30) * 110));
    const p = placeLibre(voisins, b(1600, 1600));
    for (const v of voisins) expect(chevauche(b(p.x, p.y), v, 0)).toBe(false);
  });
});

describe("amener un élément dans la vue", () => {
  const vue = { w: 800, h: 600, bas: 72 };

  it("ne bouge pas s'il se voit déjà en entier", () => {
    const cam = { x: 80, y: 80, z: 1 };
    expect(montrer(cam, b(0, 0), vue)).toEqual(cam);
  });

  it("glisse juste assez, sans changer le zoom", () => {
    expect(montrer({ x: 0, y: 0, z: 1 }, b(750, 100), vue)).toEqual({ x: -66, y: 0, z: 1 });
    expect(montrer({ x: 0, y: 0, z: 1 }, b(-50, 100), vue)).toEqual({ x: 66, y: 0, z: 1 });
    // Les commandes du bas gardent leur place.
    expect(montrer({ x: 0, y: 0, z: 1 }, b(100, 500), vue)).toEqual({ x: 0, y: -88, z: 1 });
    expect(montrer({ x: 0, y: 0, z: 2 }, b(100, -10), vue)).toEqual({ x: 0, y: 36, z: 2 });
  });

  it("recule quand l'élément est plus grand que la vue", () => {
    const c = montrer({ x: 0, y: 0, z: 1 }, b(0, 0, 1536, 100), vue);
    expect(c.z).toBe(0.5);
    expect(c.x).toBe(16);
  });
});
