import { describe, expect, it } from "vitest";

import * as M from "./minicarte";

const b = (x: number, y: number, w = 100, h = 100) => ({ x, y, w, h });

describe("la minicarte", () => {
  it("ne sert à rien quand tout est dans la vue", () => {
    const vue = b(0, 0, 100, 100);
    expect(M.toutTient([], vue)).toBe(true);
    expect(M.toutTient([b(0, 0), b(10, 10, 5, 5)], vue)).toBe(true);
    for (const dehors of [b(-1, 0), b(0, -1), b(1, 0), b(0, 1)]) expect(M.toutTient([b(0, 0), dehors], vue)).toBe(false);
  });

  it("tient le contenu et la vue, à ses proportions, avec un bord", () => {
    const large = M.bornes([b(0, 0, 2080, 100)], b(0, 0, 10, 10));
    expect(large.w).toBeCloseTo(2246.4);
    expect(large.w / large.h).toBeCloseTo(208 / 136);
    expect([large.x, large.y + large.h / 2]).toEqual([expect.closeTo(-83.2), expect.closeTo(50)]);
    const haut = M.bornes([b(0, 0, 10, 10)], b(0, 0, 10, 1000));
    expect(haut.h).toBeCloseTo(1080);
    expect(haut.w / haut.h).toBeCloseTo(208 / 136);
    expect([haut.y, haut.x + haut.w / 2]).toEqual([expect.closeTo(-40), expect.closeTo(5)]);
  });

  it("dessine tout en un seul tracé", () => {
    expect(M.tracer([b(0.4, 1.6, 10, 20), b(-5, 0, 3, 4)])).toBe("M0 2h10v20h-10zM-5 0h3v4h-3z");
    expect(M.tracer([])).toBe("");
  });

  it("un point de la minicarte donne celui du canevas, que la vue met au milieu", () => {
    expect(M.versMonde(b(100, 200, 416, 272), 52, 136)).toEqual({ x: 204, y: 472 });
    expect(M.centrer({ x: 9, y: 9, z: 2 }, { x: 100, y: 50 }, 800, 600)).toEqual({ z: 2, x: 200, y: 200 });
  });

  it("une flèche pousse la vue d'un cinquième", () => {
    const vue = b(0, 0, 1000, 500);
    const la = (t: string) => M.pousser(vue, t);
    expect(la("ArrowLeft")).toEqual({ x: 300, y: 250 });
    expect(la("ArrowRight")).toEqual({ x: 700, y: 250 });
    expect(la("ArrowUp")).toEqual({ x: 500, y: 150 });
    expect(la("ArrowDown")).toEqual({ x: 500, y: 350 });
    expect(la("a")).toBeNull();
    expect(M.pousser(b(100, 200, 1000, 500), "ArrowDown")).toEqual({ x: 600, y: 550 });
  });
});
