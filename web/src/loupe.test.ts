import { describe, expect, it } from "vitest";

import { ZOOM_MAX, ZOOM_MIN, ajuster, cran, echelleDe, recentrer } from "./loupe";

const vue = { w: 400, h: 300 };

describe("l'échelle d'une image", () => {
  it("s'ajuste à la carte sans jamais agrandir", () => {
    expect(ajuster({ w: 800, h: 300 }, vue, "page")).toBe(0.5);
    expect(ajuster({ w: 400, h: 600 }, vue, "page")).toBe(0.5);
    expect(ajuster({ w: 100, h: 100 }, vue, "page")).toBe(1);
    expect(ajuster({ w: 800, h: 3000 }, vue, "largeur")).toBe(0.5);
    expect(ajuster({ w: 100, h: 3000 }, vue, "largeur")).toBe(1);
  });
  it("sans taille connue, vaut 1", () => {
    expect(ajuster({ w: 0, h: 0 }, vue, "page")).toBe(1);
    expect(ajuster({ w: 800, h: 300 }, { w: 0, h: 0 }, "page")).toBe(1);
  });
  it("par défaut, toute la page se voit ; en largeur, elle dépasse", () => {
    expect(echelleDe(undefined, { w: 400, h: 600 }, vue)).toBe(0.5);
    expect(echelleDe("largeur", { w: 400, h: 600 }, vue)).toBe(1);
    expect([ZOOM_MIN, ZOOM_MAX]).toEqual([0.1, 8]);
  });
  it("se choisit, ou suit la carte", () => {
    expect(echelleDe(2, { w: 800, h: 300 }, vue)).toBe(2);
    expect(echelleDe("page", { w: 800, h: 300 }, vue)).toBe(0.5);
    expect(echelleDe(undefined, { w: 800, h: 300 }, vue)).toBe(0.5);
  });
});

describe("zoomer d'un cran", () => {
  it("passe par des échelles rondes, dans les deux sens", () => {
    expect(cran(1, 1)).toBe(1.25);
    expect(cran(1, -1)).toBe(0.75);
    expect(cran(0.6, 1)).toBe(0.75);
    expect(cran(0.6, -1)).toBe(0.5);
    // Presque sur un cran : on ne le compte pas deux fois.
    expect(cran(0.9999, 1)).toBe(1.25);
    expect(cran(1.0001, -1)).toBe(0.75);
  });
  it("s'arrête aux bornes", () => {
    expect(cran(ZOOM_MAX, 1)).toBe(ZOOM_MAX);
    expect(cran(ZOOM_MAX + 1, 1)).toBe(ZOOM_MAX);
    expect(cran(ZOOM_MIN, -1)).toBe(ZOOM_MIN);
    expect(cran(ZOOM_MIN / 2, -1)).toBe(ZOOM_MIN);
  });
});

describe("garder sous les yeux ce qu'on regardait", () => {
  it("le point visé reste où il est quand l'échelle change", () => {
    // Le milieu d'une vue de 400 montre le pixel 300 ; deux fois plus grand, le pixel 600.
    expect(recentrer(100, 200, 2)).toBe(400);
    expect(recentrer(100, 0, 2)).toBe(200);
    expect(recentrer(400, 200, 0.5)).toBe(100);
    expect(recentrer(0, 200, 0.5)).toBe(0);
  });
});
