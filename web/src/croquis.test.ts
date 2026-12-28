import { readFileSync } from "node:fs";

import { describe, expect, test } from "vitest";

import * as C from "./croquis";
import { contraste, evaluer, lireJetons } from "./theme/jetons";

const style = { couleur: "encre", epais: false } as const;
const trait = (f: C.Forme, plus: Partial<C.Trait> = {}): C.Trait => ({ id: "a", ordre: 1, auteur: "moi", ...style, ...f, ...plus }) as C.Trait;
const rect = (x: number, y: number, largeur: number, hauteur: number, plus?: Partial<C.Trait>) =>
  trait({ forme: "rectangle", x, y, largeur, hauteur }, plus);
const ligne = (x: number, y: number, x2: number, y2: number) => trait({ forme: "ligne", x, y, x2, y2 });
const stylo = (...points: C.Point[]) => trait({ forme: "stylo", points });
const texte = (t: string, x = 100, y = 100) => trait({ forme: "texte", x, y, texte: t });
/** Dix unités par lettre : des boîtes rondes. */
const dix: C.Mesurer = (l) => l.length * 10;

describe("la carte", () => {
  test("se reconnaît à son manifeste", () => {
    expect(C.estCroquis({ manifeste: { croquis: true } })).toBe(true);
    for (const manifeste of [{ croquis: "oui" }, {}, null, undefined]) expect(C.estCroquis({ manifeste })).toBe(false);
  });
  test("a une image de fond, ou aucune", () => {
    expect(C.fondDe({ parametres: { fond: " plan.png " } })).toBe("plan.png");
    for (const parametres of [{ fond: 3 }, {}, null, undefined]) expect(C.fondDe({ parametres })).toBe("");
  });
  test("range ses traits sous une clé à eux", () => {
    expect(C.cleTrait("ab")).toBe("trait:ab");
    expect(C.idTrait("trait:ab")).toBe("ab");
    expect(C.idTrait("autre")).toBe(null);
  });
  test("a des couleurs lisibles sur la feuille, dans les deux thèmes", () => {
    const jetons = lireJetons(["theme/jetons.css", "croquis.css"].map((f) => readFileSync(`src/${f}`, "utf8")).join("\n"));
    for (const { id } of C.COULEURS)
      for (const theme of ["encre", "papier"] as const) {
        const c = contraste(evaluer(C.encreDe(id), jetons, theme), evaluer("var(--surface-1)", jetons, theme));
        expect(c, `${id}, ${theme}`).toBeGreaterThanOrEqual(4.5);
      }
  });
  test("écrit plus gros en épais", () => {
    expect([C.epaisseur(false), C.epaisseur(true)]).toEqual([3, 7]);
    expect([C.corps(false), C.corps(true)]).toEqual([28, 44]);
    expect(C.interligne(true)).toBeCloseTo(52.8);
    expect(C.estimer("abcd", false)).toBeCloseTo(52.64);
  });
});

describe("lire un trait", () => {
  const lire = (v: unknown) => C.lireTrait("a", v);
  test("le relit comme il s'écrit", () => {
    for (const t of [
      stylo([1.5, 2], [3, 4]),
      stylo([1, 2, 0.25], [3, 4, 1]),
      ligne(0, 0, 9, 9),
      trait({ forme: "fleche", x: 1, y: 2, x2: 3, y2: 4 }, { couleur: "rouge", epais: true }),
      rect(1, 2, 3, 4),
      trait({ forme: "ellipse", x: 1, y: 2, largeur: 3, hauteur: 4 }),
      texte("Bonjour\ntoi"),
    ])
      expect(lire(C.valeurDe(t))).toEqual(t);
  });
  test("arrondit ce qu'il écrit, sauf l'ordre", () => {
    const v = C.valeurDe(rect(1.234, 2.25, 3.01, 4, { ordre: 1.234 }));
    expect(v).toEqual({ forme: "rectangle", x: 1.2, y: 2.3, largeur: 3, hauteur: 4, ordre: 1.234, auteur: "moi", couleur: "encre", epaisseur: "fin" });
    expect(C.valeurDe(stylo([1.23, 4.56, 0.123], [7, 8])).points).toBe("1.2,4.6,0.12 7,8");
    expect(C.valeurDe({ ...texte("x"), epais: true })).toMatchObject({ epaisseur: "epais" });
  });
  test("met une valeur sûre à la place de ce qu'il ne connaît pas", () => {
    const base = { forme: "ligne", x: 0, y: 0, x2: 9, y2: 9 };
    expect(lire(base)).toMatchObject({ couleur: "encre", epais: false, ordre: 0, auteur: "" });
    expect(lire({ ...base, couleur: "url(x)", epaisseur: 3, ordre: "2", auteur: {} })).toMatchObject({ couleur: "encre", epais: false, ordre: 0, auteur: "" });
    expect(lire({ ...base, ordre: Infinity })).toMatchObject({ ordre: 0 });
    // Une pression impossible ne compte pas.
    for (const p of ["1,1,2", "1,1,-1", "1,1,a"]) expect(lire({ forme: "stylo", points: p })).toMatchObject({ points: [[1, 1]] });
    expect(lire({ forme: "stylo", points: "1,1,0" })).toMatchObject({ points: [[1, 1, 0]] });
  });
  test("refuse ce qui n'est pas une forme de la feuille", () => {
    const l = { forme: "ligne", x: 0, y: 0, x2: 9, y2: 9 };
    const r = { forme: "rectangle", x: 0, y: 0, largeur: 9, hauteur: 9 };
    const t = { forme: "texte", x: 0, y: 0, texte: "x" };
    for (const v of [
      null, "x", {}, { ...l, forme: "script" }, { ...l, x: "0" }, { ...l, y: NaN }, { ...l, x: 2401 }, { ...l, x: -1201 },
      { ...l, y: 1601 }, { ...l, y: -801 }, { ...l, x2: 2401 }, { ...l, y2: 1601 }, { ...l, x2: undefined }, { ...l, y2: undefined },
      { ...r, largeur: 0 }, { ...r, hauteur: 0 }, { ...r, largeur: 2401 }, { ...r, hauteur: 1601 },
      { ...t, texte: " \n" }, { ...t, texte: 3 }, { ...t, texte: "é".repeat(501) },
      { forme: "stylo" }, { forme: "stylo", points: "" }, { forme: "stylo", points: "1" }, { forme: "stylo", points: "1,a" },
      { forme: "stylo", points: "1,1 2401,1" }, { forme: "stylo", points: "1,1601" }, { forme: "stylo", points: ",1" },
      { forme: "stylo", points: Array(2001).fill("1,1").join(" ") },
    ])
      expect(lire(v), JSON.stringify(v)?.slice(0, 80)).toBe(null);
  });
  test("prend les bornes", () => {
    expect(lire({ forme: "ligne", x: -1200, y: -800, x2: 2400, y2: 1600 })).not.toBe(null);
    expect(lire({ forme: "texte", x: 0, y: 0, texte: "é".repeat(500) })).not.toBe(null);
    expect(lire({ forme: "stylo", points: Array(2000).fill("1,1").join(" ") })).not.toBe(null);
  });
  test("range du fond au devant, 5 000 au plus", () => {
    const l = [rect(0, 0, 9, 9, { id: "b", ordre: 2 }), rect(0, 0, 9, 9, { id: "a", ordre: 2 }), rect(0, 0, 9, 9, { id: "c", ordre: 1 })];
    expect(C.ranger(l).map((t) => t.id)).toEqual(["c", "a", "b"]);
    expect(l[0].id).toBe("b");
    expect(C.ranger([l[1], l[0]]).map((t) => t.id)).toEqual(["a", "b"]);
    const trop = Array.from({ length: 5001 }, (_, i) => rect(0, 0, 9, 9, { id: `t${i}`, ordre: i }));
    expect(C.ranger(trop)).toHaveLength(5000);
    expect(C.ranger(trop).at(-1)!.ordre).toBe(4999);
  });
});

describe("toucher une forme", () => {
  test("connaît sa boîte", () => {
    expect(C.boite(stylo([5, 9], [1, 2], [3, 20]))).toEqual({ x: 1, y: 2, l: 4, h: 18 });
    expect(C.boite(ligne(9, 1, 2, 5))).toEqual({ x: 2, y: 1, l: 7, h: 4 });
    expect(C.boite(rect(1, 2, 3, 4))).toEqual({ x: 1, y: 2, l: 3, h: 4 });
    expect(C.boite(texte("ab\nabcd"), dix)).toEqual({ x: 100, y: 100, l: 40, h: 2 * C.interligne(false) });
  });
  test("mesure la distance à un segment, bouts compris", () => {
    expect(C.distance([5, 3], [0, 0], [10, 0])).toBe(3);
    expect(C.distance([13, 4], [0, 0], [10, 0])).toBe(5);
    expect(C.distance([-3, 4], [0, 0], [10, 0])).toBe(5);
    expect(C.distance([3, 4], [0, 0], [0, 0])).toBe(5);
    expect(C.distance([1, 5], [3, 0], [3, 10])).toBe(2);
  });
  test("se touche sur son bord, à la moitié de son trait près", () => {
    const r = rect(100, 100, 100, 100);
    const en = (x: number, y: number, rayon = 4) => C.touche(r, [x, y], [x, y], rayon);
    expect(en(100, 150)).toBe(true);
    expect(en(150, 200)).toBe(true);
    expect(en(200, 150)).toBe(true);
    expect(en(150, 100)).toBe(true);
    expect(en(150, 150)).toBe(false);
    // 4 + 3 / 2.
    expect([en(94.5, 150), en(94.4, 150), en(205.5, 150), en(205.6, 150)]).toEqual([true, false, true, false]);
    expect([en(150, 94.5), en(150, 94.4), en(150, 205.5), en(150, 205.6)]).toEqual([true, false, true, false]);
    expect(C.touche({ ...r, epais: true }, [93, 150], [93, 150], 4)).toBe(true);
  });
  test("se touche d'un geste qui la traverse", () => {
    const l = ligne(0, 100, 200, 100);
    expect(C.touche(l, [100, 0], [100, 300], 1)).toBe(true);
    expect(C.touche(l, [100, 0], [100, 97.5], 1)).toBe(true);
    expect(C.touche(l, [100, 0], [100, 97], 1)).toBe(false);
    expect(C.touche(l, [300, 0], [300, 300], 1)).toBe(false);
    // Les deux boîtes se croisent, pas les traits.
    expect(C.touche(ligne(0, 0, 200, 200), [100, 0], [200, 90], 1)).toBe(false);
    expect(C.touche(ligne(0, 0, 200, 200), [100, 0], [0, 100], 1)).toBe(true);
    expect(C.touche(rect(100, 100, 100, 100), [140, 140], [160, 160], 4)).toBe(false);
  });
  test("un point, une ellipse et un texte se touchent", () => {
    expect(C.touche(stylo([50, 50]), [52, 50], [52, 50], 1)).toBe(true);
    const e = trait({ forme: "ellipse", x: 100, y: 100, largeur: 200, hauteur: 100 });
    const en = (x: number, y: number) => C.touche(e, [x, y], [x, y], 2);
    expect([en(100, 150), en(200, 100), en(300, 150), en(200, 200)]).toEqual([true, true, true, true]);
    expect([en(102, 102), en(200, 150)]).toEqual([false, false]);
    const t = texte("abcd");
    expect(C.touche(t, [0, 0], [120, 115], 1, dix)).toBe(true);
    expect(C.touche(t, [150, 115], [150, 115], 1, dix)).toBe(false);
  });
  test("se choisit : celle de devant, puis celle qui entoure", () => {
    const l = [rect(100, 100, 200, 200, { id: "grand" }), rect(100, 100, 200, 200, { id: "devant" }), stylo([200, 200], [210, 200]), texte("abcd", 400, 400)];
    expect(C.viser(l, [100, 150], 4)?.id).toBe("devant");
    expect(C.viser(l, [205, 200], 4)?.forme).toBe("stylo");
    expect(C.viser(l, [150, 150], 4)?.id).toBe("devant");
    expect(C.viser(l, [420, 420], 4, dix)?.forme).toBe("texte");
    expect(C.viser(l, [600, 600], 4)).toBe(null);
    const e = trait({ forme: "ellipse", x: 0, y: 0, largeur: 90, hauteur: 90 });
    expect(C.viser([e], [45, 45], 4)).toBe(e);
    // Un trait fermé n'a pas d'intérieur.
    expect(C.viser([stylo([0, 0], [90, 0], [90, 90], [0, 90], [0, 0])], [45, 45], 4)).toBe(null);
  });
});

describe("bouger une forme", () => {
  test("ramène un point sur la feuille", () => {
    expect(C.borner([-1, 900])).toEqual([0, 800]);
    expect(C.borner([1300, -5, 0.5])).toEqual([1200, 0, 0.5]);
    expect(C.borner([5, 6])).toEqual([5, 6]);
  });
  test("la déplace sans la sortir de la feuille", () => {
    expect(C.deplacer(rect(10, 10, 100, 100), 5, -3)).toMatchObject({ x: 15, y: 7, largeur: 100, hauteur: 100 });
    expect(C.deplacer(rect(10, 10, 100, 100), -50, -50)).toMatchObject({ x: 0, y: 0 });
    expect(C.deplacer(rect(10, 10, 100, 100), 5000, 5000)).toMatchObject({ x: 1100, y: 700 });
    expect(C.deplacer(ligne(10, 20, 30, 5), 1, 2)).toMatchObject({ x: 11, y: 22, x2: 31, y2: 7 });
    expect(C.deplacer(stylo([1, 2], [3, 4, 0.5]), 10, 20)).toMatchObject({ points: [[11, 22], [13, 24, 0.5]] });
    expect(C.deplacer(texte("abcd"), 5000, 0, dix)).toMatchObject({ x: 1160 });
    // Plus large que la feuille : elle part du bord.
    expect(C.deplacer(texte("a".repeat(200)), 10, 0, dix)).toMatchObject({ x: 0 });
  });
  test("l'étire par son bout ou son coin", () => {
    expect(C.etirer(ligne(0, 0, 50, 50), 10, -10)).toMatchObject({ x: 0, y: 0, x2: 60, y2: 40 });
    expect(C.etirer(ligne(0, 0, 50, 50), 5000, 5000)).toMatchObject({ x2: 1200, y2: 800 });
    const courte = trait({ forme: "fleche", x: 0, y: 0, x2: 10, y2: 0 });
    expect(C.etirer(courte, -7, 0)).toBe(courte);
    expect(C.etirer(courte, -5, 0)).toMatchObject({ x2: 5 });
    expect(C.etirer(rect(10, 10, 50, 50), 10, 20)).toMatchObject({ x: 10, y: 10, largeur: 60, hauteur: 70 });
    expect(C.etirer(rect(10, 10, 50, 50), -100, -100)).toMatchObject({ largeur: 5, hauteur: 5 });
    expect(C.etirer(rect(10, 10, 50, 50), 5000, 5000)).toMatchObject({ largeur: 1190, hauteur: 790 });
    expect(C.etirer(trait({ forme: "ellipse", x: 1198, y: 798, largeur: 5, hauteur: 5 }), 9, 9)).toMatchObject({ largeur: 5, hauteur: 5 });
    for (const t of [stylo([1, 1]), texte("x")]) expect(C.etirer(t, 5, 5)).toBe(t);
    expect([ligne(0, 0, 1, 1), rect(0, 0, 1, 1), stylo([1, 1]), texte("x")].map(C.etirable)).toEqual([true, true, false, false]);
  });
  test("la trace d'un geste, dans tous les sens", () => {
    expect(C.tracer("fleche", [9, 9], [1, 2])).toEqual({ forme: "fleche", x: 9, y: 9, x2: 1, y2: 2 });
    expect(C.tracer("rectangle", [9, 9], [1, 2])).toEqual({ forme: "rectangle", x: 1, y: 2, largeur: 8, hauteur: 7 });
    expect(C.tracer("rectangle", [0, 0], [5, 5])).not.toBe(null);
    expect(C.tracer("fleche", [0, 0], [5, 0])).not.toBe(null);
    expect(C.tracer("fleche", [0, 0], [3, 3])).toBe(null);
    expect(C.tracer("rectangle", [0, 0], [90, 4])).toBe(null);
    expect(C.tracer("rectangle", [0, 0], [4, 90])).toBe(null);
  });
  test("la pose au clavier, autour d'un point", () => {
    expect(C.poser("fleche", [600, 400])).toEqual({ forme: "fleche", x: 520, y: 400, x2: 680, y2: 400 });
    expect(C.poser("stylo", [600, 400])).toMatchObject({ forme: "ligne" });
    expect(C.poser("rectangle", [600, 400])).toEqual({ forme: "rectangle", x: 500, y: 340, largeur: 200, hauteur: 120 });
  });
  test("replie un texte trop large, aux espaces", () => {
    expect(C.replier("un deux trois", false, 80, dix)).toBe("un deux\ntrois");
    expect(C.replier("un deux trois", false, 70, dix)).toBe("un deux\ntrois");
    expect(C.replier("un deux trois", false, 60, dix)).toBe("un\ndeux\ntrois");
    expect(C.replier("anticonstitutionnel oui", false, 60, dix)).toBe("anticonstitutionnel\noui");
    expect(C.replier("a b\nc", false, 900, dix)).toBe("a b\nc");
  });
});

test("dit une forme et où elle est", () => {
  expect(C.direTrait(rect(0, 0, 100, 100))).toBe("Rectangle, en haut à gauche");
  expect(C.direTrait(rect(500, 350, 100, 100, { couleur: "bleu" }))).toBe("Rectangle, bleu, au milieu");
  expect(C.direTrait(trait({ forme: "fleche", x: 1000, y: 700, x2: 1100, y2: 700 }))).toBe("Flèche, en bas à droite");
  expect(C.direTrait(texte("Quai\nnord", 0, 0))).toBe("Texte « Quai nord », en haut à gauche");
  expect(C.direTrait(ligne(350, 0, 440, 0))).toBe("Ligne, en haut à gauche");
  expect(C.direTrait(ligne(410, 270, 410, 270))).toBe("Ligne, au milieu");
  expect(C.direTrait(ligne(800, 0, 800, 0))).toBe("Ligne, en haut à droite");
  expect(C.direTrait(ligne(800, 400, 800, 400))).toBe("Ligne, au milieu à droite");
  expect(C.direTrait(ligne(0, 750, 0, 750))).toBe("Ligne, en bas à gauche");
  expect(C.direTrait(ligne(400, 750, 400, 750))).toBe("Ligne, en bas");
  expect(C.direTrait(ligne(400, 0, 400, 0))).toBe("Ligne, en haut");
  expect(C.direTrait(ligne(800, 600, 800, 600))).toBe("Ligne, en bas à droite");
  expect(C.direTrait(stylo([0, 400]))).toBe("Trait, au milieu à gauche");
  expect(C.direTrait(trait({ forme: "ellipse", x: 0, y: 0, largeur: 9, hauteur: 9 }))).toBe("Ellipse, en haut à gauche");
});
