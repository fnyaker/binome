import { describe, expect, it } from "vitest";

import { CAMERA_DEPART, toutVoir } from "./gestes";
import { autour, boiteVue, chevauche, montrer, placeLibre, premiereVue } from "./place";

const b = (x: number, y: number, w = 100, h = 100) => ({ x, y, w, h });
/** Une vue sans bords : elle ne choisit rien. */
const PARTOUT = b(-1e6, -1e6, 2e6, 2e6);

describe("poser un élément sans couvrir les autres", () => {
  it("deux boîtes se touchent quand il y a moins que l'écart entre elles", () => {
    expect(chevauche(b(0, 0), b(50, 50), 0)).toBe(true);
    expect(chevauche(b(0, 0), b(100, 0), 0)).toBe(false);
    expect(chevauche(b(0, 0), b(0, 100), 0)).toBe(false);
    expect(chevauche(b(100, 0), b(0, 0), 0)).toBe(false);
    expect(chevauche(b(0, 100), b(0, 0), 0)).toBe(false);
    expect(chevauche(b(0, 0), b(110, 0), 20)).toBe(true);
    expect(chevauche(b(0, 0), b(120, 0), 20)).toBe(false);
    for (const [x, y] of [[110, 0], [-110, 0], [0, 110], [0, -110]]) expect(chevauche(b(0, 0), b(x, y), 20), `${x} ${y}`).toBe(true);
    for (const [x, y] of [[-120, 0], [0, 120], [0, -120]]) expect(chevauche(b(0, 0), b(x, y), 20), `${x} ${y}`).toBe(false);
  });

  it("disent ce que montre une caméra, et leur contour", () => {
    expect(boiteVue({ x: 100, y: -50, z: 2 }, 800, 600)).toEqual(b(-50, 25, 400, 300));
    expect(autour([b(10, 20, 5, 5), b(-10, 30, 5, 50)])).toEqual(b(-10, 20, 25, 60));
  });

  it("garde la place voulue si elle est libre", () => {
    expect(placeLibre([], b(10, 20), PARTOUT)).toEqual({ x: 10, y: 20 });
    expect(placeLibre([b(500, 500)], b(10, 20), PARTOUT)).toEqual({ x: 10, y: 20 });
  });

  it("sinon prend la place libre la plus proche, à 24 px du voisin", () => {
    // Voulue un peu à droite du voisin : elle glisse à sa droite.
    expect(placeLibre([b(0, 0)], b(60, 0), PARTOUT)).toEqual({ x: 124, y: 0 });
    expect(placeLibre([b(0, 0)], b(-60, 0), PARTOUT)).toEqual({ x: -124, y: 0 });
    expect(placeLibre([b(0, 0)], b(0, 60), PARTOUT)).toEqual({ x: 0, y: 124 });
    expect(placeLibre([b(0, 0)], b(0, -60), PARTOUT)).toEqual({ x: 0, y: -124 });
  });

  it("ne tombe pas sur un second voisin", () => {
    const voisins = [b(0, 0), b(124, 0)];
    const p = placeLibre(voisins, b(60, 10), PARTOUT);
    for (const v of voisins) expect(chevauche(b(p.x, p.y), v, 24)).toBe(false);
    expect(p).toEqual({ x: 60, y: 124 });
  });

  it("reste dans la vue tant qu'il y a de la place, même plus loin", () => {
    const vue = b(0, 0, 1000, 600);
    // Une colonne au milieu : dessous serait plus près, mais ne se verrait pas.
    const colonne = b(300, 0, 400, 600);
    expect(placeLibre([colonne], b(400, 450, 200, 100), vue)).toEqual({ x: 724, y: 450 });
    expect(placeLibre([colonne], b(400, 450, 200, 100), PARTOUT)).toEqual({ x: 400, y: 624 });
    // Contre chaque bord de la vue, sans le dépasser.
    expect(placeLibre([colonne], b(710, 0, 276, 100), vue)).toEqual({ x: 724, y: 0 });
    expect(placeLibre([colonne, b(724, 0, 20, 600)], b(710, 0, 276, 100), vue)).toEqual({ x: 0, y: 0 });
    expect(placeLibre([colonne], b(710, 0, 277, 100), vue).x).toBe(724);
    expect(placeLibre([b(0, 0, 1000, 476)], b(0, 400, 100, 100), vue)).toEqual({ x: 0, y: 500 });
    expect(placeLibre([], b(-50, -30), vue)).toEqual({ x: 0, y: 0 });
    expect(placeLibre([], b(950, 580), vue)).toEqual({ x: 900, y: 500 });
    // Une vue qui ne commence pas à l'origine.
    expect(placeLibre([], b(0, 0), b(1000, 2000, 300, 300))).toEqual({ x: 1000, y: 2000 });
  });

  it("sort de la vue quand elle est pleine, ou trop petite", () => {
    const vue = b(0, 0, 1000, 600);
    expect(placeLibre([vue], b(400, 450), vue)).toEqual({ x: 400, y: 624 });
    expect(placeLibre([], b(-500, 250, 2000, 100), vue)).toEqual({ x: -500, y: 250 });
  });

  it("reste rapide sur un canevas très chargé", () => {
    const voisins = Array.from({ length: 900 }, (_, i) => b((i % 30) * 110, Math.floor(i / 30) * 110));
    const p = placeLibre(voisins, b(1600, 1600), b(1400, 1400, 500, 500));
    // Rien de libre à côté : à droite de tout, à la hauteur voulue.
    expect(p).toEqual({ x: 29 * 110 + 100 + 24, y: 1600 });
  });

  it("cherche autour des voisins les plus proches, où qu'ils soient dans la liste", () => {
    // Quarante éléments lointains, puis celui qui gêne.
    const loin = Array.from({ length: 40 }, (_, i) => b(i % 2 ? 5000 : -5000, 5000 + i * 200));
    expect(placeLibre([...loin, b(0, 0)], b(60, 0), PARTOUT)).toEqual({ x: 124, y: 0 });
  });

  it("tient compte des deux tailles", () => {
    expect(placeLibre([b(0, 0, 300, 50)], b(200, 0, 40, 80), PARTOUT)).toEqual({ x: 200, y: 74 });
    expect(placeLibre([b(0, 0, 300, 50)], b(100, -20, 40, 80), PARTOUT)).toEqual({ x: 100, y: -104 });
    expect(placeLibre([b(0, 0, 50, 300)], b(-10, 100, 40, 80), PARTOUT)).toEqual({ x: -64, y: 100 });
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

  it("tient compte du zoom et des deux bords", () => {
    expect(montrer({ x: 0, y: 0, z: 2 }, b(400, 200), vue)).toEqual({ x: -216, y: -88, z: 2 });
    expect(montrer({ x: 0, y: 0, z: 0.5 }, b(1500, 900), vue)).toEqual({ x: -16, y: 0, z: 0.5 });
  });

  it("ne recule que si l'élément dépasse les marges, en largeur ou en hauteur", () => {
    // 800 et 528 (600 moins les commandes), moins 16 de chaque côté.
    expect(montrer({ x: 0, y: 0, z: 1 }, b(0, 0, 768, 100), vue)).toEqual({ x: 16, y: 16, z: 1 });
    expect(montrer({ x: 0, y: 0, z: 1 }, b(0, 0, 100, 496), vue)).toEqual({ x: 16, y: 16, z: 1 });
    expect(montrer({ x: 0, y: 0, z: 2 }, b(0, 0, 500, 50), vue).z).toBeLessThan(2);
    expect(montrer({ x: 0, y: 0, z: 2 }, b(0, 0, 50, 300), vue).z).toBeLessThan(2);
    expect(montrer({ x: 0, y: 0, z: 0.5 }, b(0, 0, 1536, 992), vue)).toEqual({ x: 16, y: 16, z: 0.5 });
    expect(montrer({ x: 0, y: 0, z: 1 }, b(0, 0, 770, 100), vue).z).toBeLessThan(1);
    expect(montrer({ x: 0, y: 0, z: 1 }, b(0, 0, 100, 498), vue).z).toBeLessThan(1);
  });

  it("recule quand l'élément est plus grand que la vue", () => {
    const c = montrer({ x: 0, y: 0, z: 1 }, b(0, 0, 1536, 100), vue);
    expect(c.z).toBe(0.5);
    expect(c.x).toBe(16);
  });
});

describe("la première vue d'un canevas", () => {
  it("reste à 100 % quand tout y tient, bords compris", () => {
    expect(premiereVue([], 800, 600)).toEqual(CAMERA_DEPART);
    const { x, y, z } = CAMERA_DEPART;
    const coin = b(-x / z, -y / z);
    const fond = b((800 - x) / z - 100, (600 - y) / z - 100);
    expect(premiereVue([coin, fond], 800, 600)).toEqual(CAMERA_DEPART);
  });

  it("montre l'ensemble dès qu'une carte dépasse, de chaque côté", () => {
    const { x, y, z } = CAMERA_DEPART;
    const dedans = b(100, 100);
    for (const dehors of [
      b(-x / z - 1, 100),
      b(100, -y / z - 1),
      b((800 - x) / z - 99, 100),
      b(100, (600 - y) / z - 99),
    ])
      expect(premiereVue([dedans, dehors], 800, 600)).toEqual(toutVoir([dedans, dehors], 800, 600));
  });
});
