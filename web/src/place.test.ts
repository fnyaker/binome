import { describe, expect, it } from "vitest";

import { type Boite, toutVoir } from "./gestes";
import { PAS, autour, boiteVue, milieu, montrer, placeLibre, seTouchent } from "./place";

const b = (x: number, y: number, w: number, h: number): Boite => ({ x, y, w, h });
const VUE = b(0, 0, 1000, 600);

describe("les boîtes", () => {
  it("se touchent quand elles sont plus proches que l'écart", () => {
    const a = b(0, 0, 10, 10);
    for (const [autre, attendu] of [
      [b(9, 9, 5, 5), true],
      [b(10, 0, 5, 5), false],
      [b(-5, 0, 5, 5), false],
      [b(0, 10, 5, 5), false],
      [b(0, -5, 5, 5), false],
    ] as const) {
      expect(seTouchent(a, autre)).toBe(attendu);
      expect(seTouchent(a, autre, 1)).toBe(true);
      expect(seTouchent(autre, a, 1)).toBe(true);
    }
  });

  it("disent ce que montre une caméra, leur milieu et leur contour", () => {
    expect(boiteVue({ x: 100, y: -50, z: 2 }, 800, 600)).toEqual(b(-50, 25, 400, 300));
    expect(milieu(b(10, 20, 100, 50))).toEqual({ x: 60, y: 45 });
    expect(autour([b(10, 20, 5, 5), b(-10, 30, 5, 50)])).toEqual(b(-10, 20, 25, 60));
  });
});

describe("placeLibre", () => {
  it("prend le milieu de la vue, sur le quadrillage", () => {
    expect(placeLibre(200, 100, [], VUE)).toEqual({ x: 400, y: 260 });
    expect(placeLibre(200, 100, [], b(1000, 0, 1000, 600))).toEqual({ x: 1400, y: 260 });
    expect(placeLibre(200, 100, [], VUE, { x: 107, y: 88 })).toEqual({ x: 0, y: 40 });
  });

  it("pose au plus près sans rien recouvrir, avec un écart", () => {
    const poses: Boite[] = [];
    for (let i = 0; i < 9; i++) {
      const p = placeLibre(200, 100, poses, VUE);
      const neuve = b(p.x, p.y, 200, 100);
      expect(poses.some((a) => seTouchent(a, neuve, PAS))).toBe(false);
      poses.push(neuve);
    }
    // Le deuxième passe dessous (120 de haut) plutôt qu'à côté (220 de large).
    expect(poses.slice(0, 3)).toEqual([b(400, 260, 200, 100), b(400, 380, 200, 100), b(400, 140, 200, 100)]);
    expect(poses[3]).toEqual(b(620, 260, 200, 100));
    expect(poses[4]).toEqual(b(180, 260, 200, 100));
  });

  it("reste dans la vue tant qu'il y a de la place, même plus loin", () => {
    // Une colonne au milieu : dessous serait plus près, mais hors de la vue.
    const colonne = b(300, 0, 400, 600);
    expect(placeLibre(200, 300, [colonne], VUE)).toEqual({ x: 720, y: 160 });
    // Contre chaque bord de la vue, sans le dépasser.
    expect(placeLibre(280, 300, [colonne], VUE)).toEqual({ x: 720, y: 160 });
    expect(placeLibre(280, 300, [colonne, b(720, 0, 20, 600)], VUE)).toEqual({ x: 0, y: 160 });
    expect(placeLibre(1000, 280, [b(0, 0, 10, 300)], VUE)).toEqual({ x: 0, y: 320 });
    expect(placeLibre(1000, 280, [b(0, 300, 10, 300)], VUE)).toEqual({ x: 0, y: 0 });
  });

  it("cherche jusqu'au bout de la vue avant d'en sortir", () => {
    // Dessous serait plus près, mais dépasserait.
    expect(placeLibre(160, 100, [b(0, 0, 800, 600)], VUE)).toEqual({ x: 820, y: 260 });
    // D'un bord à l'autre d'une vue plus large que haute.
    expect(placeLibre(200, 100, [b(-400, -900, 1100, 2400)], VUE, { x: 0, y: 300 })).toEqual({ x: 720, y: 260 });
  });

  it("sort de la vue quand elle est pleine, au plus près", () => {
    expect(placeLibre(200, 100, [VUE], VUE)).toEqual({ x: 400, y: 620 });
    // Plus grand que la vue : il commence quand même en son milieu.
    expect(placeLibre(2000, 100, [], VUE)).toEqual({ x: -500, y: 260 });
  });
});

describe("montrer", () => {
  const c = { x: 0, y: 0, z: 1 };
  it("ne bouge pas la vue si l'élément y est déjà, bords compris", () => {
    expect(montrer(c, b(0, 0, 1000, 600), 1000, 600)).toBe(c);
    expect(montrer(c, b(500, 300, 100, 100), 1000, 600)).toBe(c);
  });
  it("la déplace juste assez, de chaque côté", () => {
    expect(montrer(c, b(1100, 0, 100, 100), 1000, 600)).toEqual({ x: -224, y: 24, z: 1 });
    expect(montrer(c, b(-10, 300, 100, 100), 1000, 600)).toEqual({ x: 34, y: 0, z: 1 });
    expect(montrer(c, b(300, -1, 100, 100), 1000, 600)).toEqual({ x: 0, y: 25, z: 1 });
    expect(montrer(c, b(300, 501, 100, 100), 1000, 600)).toEqual({ x: 0, y: -25, z: 1 });
    expect(montrer({ x: 10, y: 10, z: 0.5 }, b(3000, 0, 100, 100), 1000, 600)).toEqual({ x: -574, y: 24, z: 0.5 });
  });
  it("compte la position et la taille à l'échelle de la vue", () => {
    expect(montrer({ x: 0, y: 0, z: 0.5 }, b(100, 1400, 100, 200), 1000, 600)).toEqual({ x: 0, y: -224, z: 0.5 });
  });
  it("ne recule que si l'élément et ses marges dépassent, en largeur ou en hauteur", () => {
    expect(montrer(c, b(2000, 0, 952, 100), 1000, 600)).toEqual({ x: -1976, y: 24, z: 1 });
    expect(montrer(c, b(0, 2000, 100, 552), 1000, 600)).toEqual({ x: 24, y: -1976, z: 1 });
    for (const trop of [b(2000, 0, 960, 100), b(0, 2000, 100, 560)])
      expect(montrer(c, trop, 1000, 600)).toEqual(toutVoir([trop], 1000, 600));
  });
  it("recule si l'élément dépasse la vue", () => {
    const large = b(0, 0, 2000, 100);
    const vu = montrer(c, large, 1000, 600);
    expect(vu.z).toBeCloseTo(968 / 2000);
    expect(montrer(c, b(2000, 0, 952, 552), 1000, 600).z).toBe(1);
    expect(montrer(c, b(2000, 0, 10, 700), 1000, 600).z).toBeLessThan(1);
  });
});
