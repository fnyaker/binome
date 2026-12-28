import { describe, expect, it } from "vitest";

import * as L from "./liens";
import type { ElementJSON } from "./schema";

const carte = (publie: string[], ecoute: string[], p: Partial<ElementJSON> = {}): ElementJSON => ({
  canvas: "root", kind: "carte", x: 0, y: 0, w: 100, h: 100, text: "", manifeste: { publie, ecoute }, ...p,
});
const paires = (l: L.Relation[]) => l.map((r) => [L.cleDe(r.a, r.b), r.sujets]);

describe("les relations entre les cartes", () => {
  it("vont de qui publie à qui écoute, un seul lien pour plusieurs sujets", () => {
    const l = {
      a: carte(["t", "u", "seul"], ["v"]),
      b: carte(["v"], ["t", "u"]),
      c: carte([], ["t"], { canvas: "autre" }),
      d: carte([], ["rien"]),
      n: { ...carte([], ["t"]), kind: "note" },
    };
    expect(paires(L.relations(l))).toEqual([["a b", ["t", "u", "v"]]]);
  });

  it("un sujet du projet relie des canevas différents ; une carte ne se relie pas à elle-même", () => {
    const l = { a: carte(["projet/t"], ["projet/t"]), b: carte([], ["projet/t"], { canvas: "autre" }) };
    expect(paires(L.relations(l))).toEqual([["a b", ["projet/t"]]]);
  });

  it("la clé ne dépend pas du sens", () => {
    expect([L.cleDe("a", "b"), L.cleDe("b", "a")]).toEqual(["a b", "a b"]);
  });
});

describe("les traits d'un canevas", () => {
  const l = {
    a: carte(["t", "projet/p", "projet/q"], []),
    b: carte([], ["t"]),
    c: carte([], ["t"]),
    x: carte([], ["projet/p"], { canvas: "sous" }),
    y: carte([], ["projet/q"], { canvas: "sous" }),
    f: { ...carte([], []), kind: "cadre" },
  };
  const rel = L.relations(l);
  const fils = (e: typeof l, choisis: string[], tous = false) => L.filsDuCanevas(rel, e, "root", choisis, tous);

  it("sont ceux des éléments choisis, ou tous", () => {
    expect(fils(l, [])).toEqual({ fils: [], enTrop: 0, ailleurs: [] });
    expect(fils(l, ["b"]).fils).toEqual([{ cle: "a b", a: "a", b: "b", sujets: ["t"], choisi: true }]);
    expect(fils(l, ["c"], true).fils.map((f) => [f.cle, f.choisi])).toEqual([["a c", true], ["a b", false]]);
    expect(fils(l, [], true).ailleurs).toEqual([]);
  });

  it("vers un autre canevas : une seule pastille, pour la carte choisie", () => {
    const { ailleurs } = fils(l, ["a"]);
    expect(ailleurs).toEqual([{ de: "a", canevas: "sous", vers: "x", sujets: ["projet/p", "projet/q"] }]);
    expect(L.filsDuCanevas(rel, l, "sous", ["x"], false).ailleurs).toEqual([
      { de: "x", canevas: "root", vers: "a", sujets: ["projet/p"] },
    ]);
    expect(L.filsDuCanevas(rel, l, "vide", ["x"], true)).toEqual({ fils: [], enTrop: 0, ailleurs: [] });
  });

  it("d'un cadre plié partent les traits de ce qu'il cache, réunis", () => {
    const p = { ...l, b: { ...l.b, cadre: "f" }, c: { ...l.c, cadre: "f" }, f: { ...l.f, plie: true } };
    expect(fils(p, ["f"]).fils).toEqual([{ cle: "a f", a: "a", b: "f", sujets: ["t"], choisi: true }]);
    // Entre deux cartes du même cadre plié, rien à dessiner.
    expect(fils({ ...p, a: { ...l.a, cadre: "f" } } as typeof l, [], true).fils).toEqual([]);
  });

  it("une carte disparue n'en a plus", () => {
    const { b: _b, x: _x, y: _y, ...reste } = l;
    expect(fils(reste as unknown as typeof l, ["a"])).toMatchObject({ fils: [{ cle: "a c" }], ailleurs: [] });
  });

  it("au-delà du plafond, les autres sont comptés", () => {
    const n = 30;
    const beaucoup = Object.fromEntries(Array.from({ length: n }, (_, i) => [`k${i}`, carte(["t"], ["t"])]));
    const r = L.relations(beaucoup);
    expect(r).toHaveLength((n * (n - 1)) / 2);
    const { fils, enTrop } = L.filsDuCanevas(r, beaucoup, "root", ["k29"], true);
    expect([fils.length, enTrop]).toEqual([400, 35]);
    expect(fils.slice(0, 29).every((f) => f.choisi)).toBe(true);
    expect(fils[29].choisi).toBe(false);
    expect(L.filsDuCanevas(r.slice(0, 400), beaucoup, "root", [], true).enTrop).toBe(0);
  });
});

describe("un échange du bus", () => {
  const l = { a: carte([], []), b: carte([], [], { cadre: "f" }), f: { ...carte([], []), kind: "cadre", plie: true } };
  it("fait vivre les traits de la carte qui publie vers celles qui reçoivent", () => {
    expect(L.faireVivre(l, { de: { id: "carte:a" } }, ["b", "a"])).toEqual(["a f"]);
    expect(L.faireVivre(l, { de: { id: "carte:b" } }, ["b", "a"])).toEqual(["a f"]);
  });
  it("d'un agent ou d'on ne sait qui : aucun", () => {
    for (const e of [{ de: { id: "agent-1" } }, { de: { id: 3 } }, {}]) expect(L.faireVivre(l, e, ["a"])).toEqual([]);
  });
});

it("les sujets se nomment en peu de place", () => {
  expect([["a"], ["a", "b"], ["a", "b", "c"]].map(L.nommer)).toEqual(["a", "a, b", "a et 2 autres"]);
});

describe("où passe un trait", () => {
  const b = (x: number, y: number, w = 100, h = 100) => ({ x, y, w, h });
  it("va d'un bord à l'autre, sur la ligne des centres", () => {
    expect(L.tracer(b(0, 0), b(300, 0))).toEqual({ de: { x: 100, y: 50 }, vers: { x: 300, y: 50 } });
    expect(L.tracer(b(0, 300), b(0, 0, 100, 40))).toEqual({ de: { x: 50, y: 300 }, vers: { x: 50, y: 40 } });
    expect(L.tracer(b(0, 0, 200, 100), b(200, 200, 200, 100))).toEqual({ de: { x: 150, y: 100 }, vers: { x: 250, y: 200 } });
    expect(L.tracer(b(0, 0), b(50, 50))).toBeNull();
  });

  const t = { de: { x: 0, y: 0 }, vers: { x: 100, y: 200 } };
  it("son nom est au milieu de ce qui se voit", () => {
    expect(L.milieuVisible(t, b(-500, -500, 1000, 1000))).toEqual({ x: 50, y: 100 });
    expect(L.milieuVisible(t, b(50, -500, 1000, 1000))).toEqual({ x: 75, y: 150 });
    expect(L.milieuVisible(t, b(-500, -500, 1000, 600))).toEqual({ x: 25, y: 50 });
    expect(L.milieuVisible({ de: t.vers, vers: t.de }, b(-500, 100, 1000, 600))).toEqual({ x: 75, y: 150 });
    expect(L.milieuVisible(t, b(200, 0))).toBeNull();
    expect(L.milieuVisible(t, b(0, 150, 50, 50))).toBeNull();
  });
  it("un trait droit aussi", () => {
    const plat = { de: { x: 0, y: 10 }, vers: { x: 100, y: 10 } };
    expect(L.milieuVisible(plat, b(0, 0, 50, 50))).toEqual({ x: 25, y: 10 });
    expect(L.milieuVisible(plat, b(0, 10, 50, 50))).toEqual({ x: 25, y: 10 });
    expect(L.milieuVisible(plat, b(0, -40, 50, 50))).toEqual({ x: 25, y: 10 });
    expect(L.milieuVisible(plat, b(0, 11, 50, 50))).toBeNull();
    expect(L.milieuVisible(plat, b(0, -41, 50, 50))).toBeNull();
    const droit = { de: { x: 10, y: 0 }, vers: { x: 10, y: 100 } };
    expect(L.milieuVisible(droit, b(11, 0, 50, 50))).toBeNull();
    expect(L.milieuVisible(droit, b(0, 0, 50, 50))).toEqual({ x: 10, y: 25 });
  });
});
