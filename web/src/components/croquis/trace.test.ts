import { describe, expect, test } from "vitest";

import { type Point, distance } from "../../croquis";
import { courber, dessiner, simplifier } from "./trace";

const fin = { couleur: "encre", epais: false } as const;

describe("adoucir un geste", () => {
  test("laisse un point et une ligne comme ils sont", () => {
    for (const l of [[[1, 1]], [[1, 1], [5, 5]]] as Point[][]) expect(courber(l)).toBe(l);
  });
  test("garde les bouts et passe par les milieux", () => {
    const l = courber([[0, 0], [2, 0], [2, 2], [4, 2]]);
    expect(l[0]).toEqual([0, 0]);
    expect(l.at(-1)).toEqual([4, 2]);
    // Des pas courts : un seul point par morceau.
    expect(l).toEqual([[0, 0], [2, 1], [4, 2]]);
  });
  test("met plus de points quand la main va vite, huit au plus", () => {
    expect(courber([[0, 0], [8, 0], [16, 0]])).toEqual([[0, 0], [4, 0], [8, 0], [12, 0], [16, 0]]);
    expect(courber([[0, 0], [500, 0], [1000, 0]])).toHaveLength(9);
    expect(courber([[0, 0], [8, 8], [16, 0]])[2]).toEqual([8, 4]);
  });
  test("suit la pression", () => {
    expect(courber([[0, 0, 0], [8, 0, 0.5], [16, 0, 1]]).map((p) => p[2])).toEqual([0, 0.25, 0.5, 0.75, 1]);
    // Donnée par moments : elle ne s'invente pas.
    expect(courber([[0, 0, 0.5], [1, 0], [2, 0, 0.5]])[1]).toHaveLength(2);
  });
});

describe("simplifier un trait", () => {
  test("ne garde que les coins", () => {
    const l: Point[] = [];
    for (let i = 0; i <= 50; i++) l.push([i, 0]);
    for (let i = 1; i <= 50; i++) l.push([50, i]);
    expect(simplifier(l)).toEqual([[0, 0], [50, 0], [50, 50]]);
  });
  test("reste à un écart qui ne se voit pas", () => {
    const l: Point[] = Array.from({ length: 400 }, (_, i) => [i, 100 * Math.sin(i / 30)]);
    const s = simplifier(l);
    expect(s.length).toBeLessThan(80);
    for (const p of l) expect(Math.min(...s.slice(1).map((b, i) => distance(p, s[i], b)))).toBeLessThanOrEqual(0.3);
    expect(simplifier([[0, 0], [5, 0.3], [10, 0]])).toHaveLength(2);
    expect(simplifier([[0, 0], [5, 0.31], [10, 0]])).toHaveLength(3);
  });
  test("garde un aller et retour, un point, et là où la main appuie", () => {
    expect(simplifier([[0, 0], [9, 0], [0, 0]])).toEqual([[0, 0], [9, 0], [0, 0]]);
    expect(simplifier([[1, 1]])).toEqual([[1, 1]]);
    expect(simplifier([[0, 0, 0.5], [5, 0, 0.9], [10, 0, 0.5]])).toHaveLength(3);
    expect(simplifier([[0, 0, 0.5], [5, 0, 0.55], [10, 0, 0.5]])).toHaveLength(2);
    expect(simplifier([[0, 0, 0], [5, 0, 0.5], [10, 0, 1]])).toHaveLength(2);
  });
  test("tient en 2 000 points, si long soit-il", () => {
    const l: Point[] = Array.from({ length: 6000 }, (_, i) => [(i * 7) % 1200, i % 2 ? 0.5 : (i * 13) % 800]);
    const s = simplifier(l);
    // Sous la limite, sans en retirer plus qu'il ne faut.
    expect(s).toHaveLength(1025);
    expect(s[0]).toEqual(l[0]);
    expect(s.at(-1)).toEqual(l.at(-1));
    const juste: Point[] = Array.from({ length: 2000 }, (_, i) => [i % 1200, i % 2 ? 50 : 0]);
    expect(simplifier(juste)).toHaveLength(2000);
  });
});

describe("dessiner une forme", () => {
  test("suit les points", () => {
    expect(dessiner({ ...fin, forme: "stylo", points: [[1, 2], [3.456, 4], [5, 6, 0.5]] })).toEqual({ d: "M1 2L3.46 4L5 6", plein: false });
    expect(dessiner({ ...fin, forme: "stylo", points: [[1, 2]] })).toEqual({ d: "M1 2L1.01 2", plein: false });
  });
  test("donne à un trait au stylet le relief de la main", () => {
    // Rayon : 1,5 × (0,3 + 1,4 × pression).
    const un = dessiner({ ...fin, forme: "stylo", points: [[10, 10, 0.5]] });
    expect(un).toEqual({ d: "M8.5 10a1.5 1.5 0 1 1 3 0a1.5 1.5 0 1 1 -3 0z", plein: true });
    const deux = dessiner({ ...fin, forme: "stylo", points: [[10, 10, 0.5], [20, 10, 0], [20, 10, 0]] });
    expect(deux.d).toBe(
      `${un.d}M19.55 10a0.45 0.45 0 1 1 0.9 0a0.45 0.45 0 1 1 -0.9 0zM10 8.5L20 9.55L20 10.45L10 11.5zM19.55 10a0.45 0.45 0 1 1 0.9 0a0.45 0.45 0 1 1 -0.9 0z`,
    );
    const bas = dessiner({ ...fin, forme: "stylo", points: [[0, 0, 0.5], [0, 10, 0.5]] });
    expect(bas.d).toContain("M1.5 0L1.5 10L-1.5 10L-1.5 0z");
  });
  test("ferme un rectangle et une ellipse", () => {
    const b = { ...fin, x: 1, y: 2, largeur: 30, hauteur: 40 };
    expect(dessiner({ ...b, forme: "rectangle" })).toEqual({ d: "M1 2h30v40h-30z", plein: false });
    expect(dessiner({ ...b, forme: "ellipse" })).toEqual({ d: "M1 22a15 20 0 1 1 30 0a15 20 0 1 1 -30 0z", plein: false });
  });
  test("met une pointe au bout d'une flèche, pas d'une ligne", () => {
    const l = { ...fin, x: 0, y: 0, x2: 100, y2: 0 };
    expect(dessiner({ ...l, forme: "ligne" })).toEqual({ d: "M0 0L100 0", plein: false });
    // 21 de long, à 30° : 18,19 en arrière et 10,5 de côté.
    expect(dessiner({ ...l, forme: "fleche" })).toEqual({ d: "M0 0L100 0M81.81 -10.5L100 0L81.81 10.5", plein: false });
    expect(dessiner({ ...l, forme: "fleche", x2: 20 }).d).toBe("M0 0L20 0M11.34 -5L20 0L11.34 5");
    expect(dessiner({ ...l, forme: "fleche", epais: true, x2: 0, y2: 100 }).d).toBe("M0 0L0 100M16.5 71.42L0 100L-16.5 71.42");
  });
});
