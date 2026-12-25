import { beforeEach, describe, expect, it, vi } from "vitest";

import { type Scene, accrocher, arc, boite, composer, preparer, rotation, sceneVide, transformer, trouver, visible } from "./scene";

const proche = (a: number[] | null, b: number[]) => {
  expect(a).toHaveLength(b.length);
  a!.forEach((x, i) => expect(x).toBeCloseTo(b[i], 6));
};
const scene = (plus: Partial<Scene>): Scene => ({
  ...sceneVide(),
  couches: [{ nom: "a", couleur: "text", visible: true }, { nom: "b", couleur: "serie-1", visible: true }],
  ...plus,
});

describe("la géométrie", () => {
  it("un arc commence et finit où il faut, en segments fins", () => {
    const a = arc(10, 20, 5, 5, 0, 90);
    proche(a.slice(0, 2), [15, 20]);
    proche(a.slice(-2), [10, 25]);
    expect(a).toHaveLength(2 * 24);
    expect(arc(0, 0, 1, 1, 0, 1)).toHaveLength(6);
    expect(arc(0, 0, 1, 1, 90, 0)).toHaveLength(2 * 24);
    // Une ellipse tournée d'un quart de tour.
    const e = arc(0, 0, 4, 2, 0, 90, 90);
    proche(e.slice(0, 2), [0, 4]);
    proche(e.slice(-2), [-2, 0]);
  });

  it("compose et applique les transformations", () => {
    const m = composer([1, 0, 0, 1, 10, 0], composer(rotation(90), [2, 0, 0, 3, 0, 0]));
    proche(transformer(m, [1, 0, 0, 1, 1, 1]), [10, 2, 7, 0, 7, 2]);
    proche(composer([1, 2, 3, 4, 5, 6], [7, 8, 9, 10, 11, 12]), [31, 46, 39, 58, 52, 76]);
    expect(transformer([1, 0, 0, 1, 0, 0], [1, 2, 3])).toEqual([1, 2]);
  });

  it("la boîte compte la largeur des traits et la place des textes", () => {
    expect(boite(sceneVide())).toBeNull();
    const s = scene({
      traits: [{ couche: 0, points: [0, 0, 10, 5], largeur: 2 }, { couche: 1, points: [50, 50, 60, 60] }],
      textes: [{ couche: 1, texte: "abcde", x: 100, y: 100, taille: 10 }],
    });
    expect(boite(s)).toEqual([-1, -1, 130, 100]);
    expect(boite(scene({ traits: [{ couche: 0, points: [10, 5, 0, 0], largeur: 2 }] }))).toEqual([-1, -1, 11, 6]);
    expect(boite(s, (o) => o.couche === 0)).toEqual([-1, -1, 11, 6]);
    s.couches[0].visible = false;
    expect(boite(s, visible(s))).toEqual([50, 50, 130, 100]);
    const t = (plus: object) => boite(scene({ textes: [{ couche: 0, texte: "abcde", x: 0, y: 0, taille: 10, ...plus }] }));
    expect(t({ ancre: "center", ligne: "middle" })).toEqual([-15, -5, 15, 5]);
    expect(t({ ancre: "end", ligne: "top" })).toEqual([-30, 0, 0, 10]);
    proche(t({ angle: 90 }), [0, 0, 10, 30]);
  });

  it("accroche le point le plus proche, dans le rayon", () => {
    const s = scene({ accroches: [0, 0, 10, 0, 10, 4] });
    expect(accrocher(s, 9, 1, 3)).toEqual([10, 0]);
    expect(accrocher(s, 9, 3, 3)).toEqual([10, 4]);
    expect(accrocher(s, 0, 3, 3)).toEqual([0, 0]);
    expect(accrocher(s, 5, 0, 3)).toBeNull();
    // (0, 10) et (0, 10, 4) ne sont pas des points : y puis x.
    expect(accrocher(s, 0, 10, 3)).toBeNull();
  });

  it("le plus petit est celui dont la boîte a la plus petite aire, le premier à égalité", () => {
    const parmi = (...boites: [number, number, number, number][]) =>
      trouver(scene({ traits: boites.map((points, i) => ({ couche: 0, points, ref: `${i}` })) }), 101, 101, 0);
    // Étroit et haut, large et bas : ni la largeur ni la hauteur ne décident seules.
    expect(parmi([100, 90, 104, 110], [90, 100, 110, 105])).toBe("0");
    expect(parmi([90, 100, 110, 104], [100, 90, 105, 110])).toBe("0");
    expect(parmi([90, 100, 110, 105], [100, 90, 104, 110])).toBe("1");
    expect(parmi([100, 100, 104, 105], [100, 100, 105, 104])).toBe("0");
    const s = scene({ textes: [{ couche: 1, texte: "abc", x: 0, y: 10, taille: 10, ref: "J1" }, { couche: 0, texte: "a", x: 0, y: 10, taille: 10 }] });
    expect(trouver(s, 1, 5, 0)).toBe("J1");
    s.couches[1].visible = false;
    expect(trouver(s, 1, 5, 0)).toBeNull();
  });

  it("trouve le plus petit objet nommé sous un point", () => {
    const s = scene({
      traits: [
        { couche: 0, points: [0, 0, 100, 100], ref: "U1" },
        { couche: 0, points: [10, 10, 15, 12], ref: "R1" },
        { couche: 0, points: [18, 10, 20, 20], ref: "R1", largeur: 2 },
        { couche: 0, points: [0, 0, 5, 5] },
        { couche: 1, points: [12, 12, 13, 13], ref: "C1" },
      ],
      textes: [{ couche: 0, texte: "abc", x: 200, y: 200, taille: 10, ref: "J1" }],
    });
    expect(trouver(s, 12, 11, 0)).toBe("R1");
    expect(trouver(s, 21, 21, 0)).toBe("R1");
    expect(trouver(s, 21, 21.5, 0)).toBe("U1");
    expect(trouver(s, 12.5, 12.5, 0)).toBe("C1");
    s.couches[1].visible = false;
    expect(trouver(s, 12.5, 12.5, 0)).toBe("R1");
    expect(trouver(s, 210, 195, 0)).toBe("J1");
    expect(trouver(s, 101, 50, 0)).toBeNull();
    expect(trouver(s, 101, 50, 1)).toBe("U1");
    expect(trouver(s, -1, 50, 1)).toBe("U1");
    expect(trouver(s, 50, -1, 1)).toBe("U1");
    expect(trouver(s, 50, 101, 1)).toBe("U1");
    for (const [x, y] of [[-1.1, 50], [50, -1.1], [50, 101.1], [101.1, 50]]) expect(trouver(s, x, y, 1)).toBeNull();
  });
});

describe("le dessin", () => {
  type Appel = [string, ...unknown[]];
  let appels: Appel[];
  let ctx: CanvasRenderingContext2D;
  beforeEach(() => {
    appels = [];
    vi.stubGlobal("Path2D", class {
      pas: string[] = [];
      moveTo = (x: number, y: number) => this.pas.push(`M${x},${y}`);
      lineTo = (x: number, y: number) => this.pas.push(`L${x},${y}`);
      closePath = () => this.pas.push("Z");
    });
    const etat: Record<string, unknown> = {};
    ctx = new Proxy(etat, {
      get: (_, nom: string) =>
        nom in etat ? etat[nom] : (...a: unknown[]) =>
          appels.push([nom, ...a.map((x) => ((x as { pas?: string[] }).pas ? (x as { pas: string[] }).pas.join(" ") : x)), ...(["stroke", "fill", "fillText"].includes(nom) ? [{ ...etat }] : [])] as Appel),
    }) as unknown as CanvasRenderingContext2D;
  });
  const couleur = (j: string) => `<${j}>`;
  const de = (nom: string) => appels.filter((a) => a[0] === nom);

  it("trace les traits de même allure d'un coup, dans l'ordre des couches", () => {
    const s = scene({
      traits: [
        { couche: 1, points: [0, 0, 1, 1] },
        { couche: 0, points: [2, 2, 3, 3, 4, 2], ferme: true },
        { couche: 0, points: [5, 5, 6, 6] },
        { couche: 0, points: [0, 0, 9, 0, 9, 9], plein: true },
        { couche: 0, points: [0, 0, 8, 0], largeur: 3 },
        { couche: 0, points: [7, 7] },
      ],
    });
    preparer(s)(ctx, { k: 2, x: 10, y: 20 }, { couleur, police: "P" });
    expect(de("setTransform")).toEqual([["setTransform", 2, 0, 0, 2, 10, 20]]);
    const traces = de("stroke").map(([, chemin, e]) => [chemin, (e as Record<string, unknown>).strokeStyle, (e as Record<string, unknown>).lineWidth, (e as Record<string, unknown>).globalAlpha]);
    expect(traces).toEqual([
      ["M2,2 L3,3 L4,2 Z M5,5 L6,6", "<text>", 0.5, 1],
      ["M0,0 L8,0", "<text>", 3, 1],
      ["M0,0 L1,1", "<serie-1>", 0.5, 1],
    ]);
    expect(de("fill")).toEqual([["fill", "M0,0 L9,0 L9,9 Z", "evenodd", expect.objectContaining({ fillStyle: "<text>", lineCap: "round", lineJoin: "round" })]]);
  });

  it("les objets choisis passent devant, le reste s'efface", () => {
    const s = scene({
      traits: [{ couche: 0, points: [0, 0, 1, 1], ref: "R1" }, { couche: 1, points: [2, 2, 3, 3], ref: "R2" }],
      textes: [{ couche: 0, texte: "R1", x: 0, y: 0, taille: 10, ref: "R1" }, { couche: 0, texte: "R2", x: 0, y: 0, taille: 10, ref: "R2" }],
    });
    preparer(s, new Set(["R1"]))(ctx, { k: 1, x: 0, y: 0 }, { couleur, police: "P" });
    expect(de("stroke").map(([, c, e]) => [c, (e as Record<string, unknown>).strokeStyle, (e as Record<string, unknown>).globalAlpha, (e as Record<string, unknown>).lineWidth])).toEqual([
      ["M2,2 L3,3", "<serie-1>", 0.35, 1],
      ["M0,0 L1,1", "<accent-ink>", 1, 2],
    ]);
    expect(de("fillText").map((a) => [a[1], (a[4] as Record<string, unknown>).fillStyle, (a[4] as Record<string, unknown>).globalAlpha])).toEqual([["R1", "<accent-ink>", 1], ["R2", "<text>", 0.35]]);
    expect(ctx.globalAlpha).toBe(1);
    // Un choix que ce plan ne connaît pas n'efface rien.
    appels = [];
    preparer(s, new Set(["X"]))(ctx, { k: 1, x: 0, y: 0 }, { couleur, police: "P" });
    expect((de("stroke")[0][2] as Record<string, unknown>).globalAlpha).toBe(1);
    // Un seul trait choisi suffit.
    appels = [];
    preparer({ ...s, textes: [] }, new Set(["R1"]))(ctx, { k: 1, x: 0, y: 0 }, { couleur, police: "P" });
    expect((de("stroke")[0][2] as Record<string, unknown>).globalAlpha).toBe(0.35);
    // Un texte seul suffit.
    appels = [];
    s.traits[0].ref = undefined;
    preparer(s, new Set(["R1"]))(ctx, { k: 1, x: 0, y: 0 }, { couleur, police: "P" });
    expect((de("stroke")[0][2] as Record<string, unknown>).globalAlpha).toBe(0.35);
  });

  it("un aplat laisse voir dessous, plus encore quand autre chose est choisi", () => {
    const s = scene({ traits: [{ couche: 0, points: [0, 0, 1, 1], ref: "R1" }, { couche: 1, points: [2, 2, 3, 3] }] });
    s.couches[1].opacite = 0.3;
    for (const [choix, attendu] of [[[], [1, 0.3]], [["R1"], [0.35 * 0.3, 1]]] as const) {
      appels = [];
      preparer(s, new Set(choix))(ctx, { k: 1, x: 0, y: 0 }, { couleur, police: "P" });
      expect(de("stroke").map((a) => (a[2] as Record<string, unknown>).globalAlpha)).toEqual(attendu);
    }
  });

  it("écrit les textes à leur place, tournés, et pas ceux qu'on ne lirait pas", () => {
    const s = scene({
      textes: [
        { couche: 0, texte: "droit", x: 5, y: 6, taille: 10 },
        { couche: 0, texte: "tourné", x: 1, y: 2, taille: 50, angle: 90, ancre: "center", ligne: "top" },
        { couche: 0, texte: "minuscule", x: 0, y: 0, taille: 0.9 },
        { couche: 1, texte: "caché", x: 0, y: 0, taille: 10 },
      ],
      traits: [{ couche: 1, points: [0, 0, 1, 1] }],
    });
    s.couches[1].visible = false;
    preparer(s)(ctx, { k: 2, x: 10, y: 20 }, { couleur, police: "P", densite: 2 });
    expect(de("stroke")).toEqual([]);
    expect(de("fillText").map((a) => a.slice(1, 4))).toEqual([["droit", 0, 0], ["tourné", 0, 0]]);
    expect(de("fillText").map((a) => a[4])).toEqual([
      expect.objectContaining({ font: "100px P", textAlign: "start", textBaseline: "alphabetic" }),
      expect.objectContaining({ textAlign: "center", textBaseline: "top" }),
    ]);
    const [vue, droit, tourne] = de("setTransform").map((a) => a.slice(1) as number[]);
    expect(vue).toEqual([4, 0, 0, 4, 20, 40]);
    proche(droit, [4, 0, 0, 4, 40, 64]);
    proche(tourne, [0, 4, -4, 0, 24, 48]);
    expect(de("scale").map((a) => a.slice(1))).toEqual([[0.1, 0.1], [0.5, 0.5]]);
  });

  it("un texte de deux pixels s'écrit encore", () => {
    preparer(scene({ textes: [{ couche: 0, texte: "x", x: 0, y: 0, taille: 1 }] }))(ctx, { k: 2, x: 0, y: 0 }, { couleur, police: "P" });
    expect(de("fillText")).toHaveLength(1);
  });
});
