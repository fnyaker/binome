import { describe, expect, it } from "vitest";

import { jetonAci, lireDxf, polyligne, spline, texteMtext } from "./dxf";

/** « 0 LINE 8 a » : une paire par deux mots, `_` pour une espace. */
const dxf = (sections: Record<string, string>) =>
  `${Object.entries(sections)
    .map(([nom, corps]) => `0\nSECTION\n2\n${nom}\n${corps.trim() ? `${corps.trim().split(/\s+/).map((m) => m.replaceAll("_", " ")).join("\n")}\n` : ""}0\nENDSEC\n`)
    .join("")}0\nEOF\n`;
const lire = (entites: string, plus: Record<string, string> = {}) => lireDxf(dxf({ ...plus, ENTITIES: entites }));
const proche = (a: number[], b: number[]) => {
  expect(a).toHaveLength(b.length);
  a.forEach((x, i) => expect(x).toBeCloseTo(b[i], 5));
};
const bouts = (p: number[]) => [...p.slice(0, 2), ...p.slice(-2)];

describe("le fichier", () => {
  it("lit l'unité, les couches, leur couleur et leur état", () => {
    const s = lire("0 LINE 8 Cotes 10 0 20 0 11 1 21 1 0 LINE 8 Neuve 10 0 20 0 11 1 21 1", {
      HEADER: "9 $ACADVER 1 AC1015 9 $INSUNITS 70 4 9 $X 40 1",
      TABLES: "0 TABLE 2 LAYER 0 LAYER 2 Contour 62 1 70 0 0 LAYER 2 cotes 62 -3 70 0 0 LAYER 2 Gelée 62 7 70 5 0 LAYER 2 Nue 0 LAYER 62 0 0 ENDTAB",
    });
    expect(s.unite).toBe("mm");
    expect(s.couches).toEqual([
      { nom: "Contour", couleur: "serie-8", visible: true },
      { nom: "cotes", couleur: "serie-6", visible: false },
      { nom: "Gelée", couleur: "text", visible: false },
      { nom: "Nue", couleur: "text", visible: true },
      // Sans nom, c'est la couche 0 ; la couleur 0 ne l'éteint pas.
      { nom: "0", couleur: "text", visible: true },
      { nom: "Neuve", couleur: "text", visible: true },
    ]);
    expect(s.traits.map((t) => t.couche)).toEqual([1, 5]);
    const ligne = "0 LINE 10 0 20 0 11 1 21 1";
    expect(lire(ligne).unite).toBeNull();
    expect(lire(ligne).couches[0].nom).toBe("0");
    expect(lire(ligne, { HEADER: "9 $INSUNITS 70 0" }).unite).toBeNull();
    expect(lire(ligne, { HEADER: "70 6 1 $INSUNITS 70 6 9 $X 1 SECTION 1 ENDSEC 9 $INSUNITS 70 4" }).unite).toBe("mm");
    expect(lire(ligne, { HEADER: "70 4 40 4" }).unite).toBeNull();
    expect(lire(ligne, { HEADER: "9 $INSUNITS" }).unite).toBeNull();
    for (const [n, u] of [[1, "po"], [2, "pi"], [5, "cm"], [6, "m"], [7, "km"], [13, "µm"], [14, "dm"]]) expect(lire(ligne, { HEADER: `9 $INSUNITS 70 ${n}` }).unite).toBe(u);
  });

  it("dit pourquoi un fichier ne se lit pas", () => {
    expect(() => lireDxf("AutoCAD Binary DXF\r\n\x1a\0")).toThrow("Ce DXF est binaire : enregistre-le en DXF texte (ASCII).");
    expect(() => lireDxf("<svg>\nx")).toThrow("DXF illisible à la ligne 1 : un code de groupe est attendu.");
    expect(() => lireDxf("0\nEOF\n\nx")).toThrow("à la ligne 3");
    expect(() => lireDxf("0\r\nEOF\r\n")).toThrow("Ce fichier n'est pas un DXF lisible : il n'a pas de section ENTITIES.");
    expect(() => lireDxf("0\nSECTION\n")).toThrow("il n'a pas de section ENTITIES");
    expect(() => lireDxf("0\nEOF\n  \nx")).toThrow("à la ligne 3");
    expect(() => lire("")).toThrow("Ce DXF ne contient rien que Binome sache dessiner.");
  });

  it("dit ce qu'il n'a pas su montrer", () => {
    const l = "0 LINE 10 0 20 0 11 1 21 1";
    expect(lire(`${l} 0 HATCH 8 0 0 HATCH 8 0 0 WIPEOUT 8 0 0 VIEWPORT 8 0`).remarques).toEqual(["Non montré : HATCH (2), WIPEOUT (1)."]);
    expect(lire(`${l} 0 VIEWPORT 8 0`).remarques).toEqual([]);
  });

  it("laisse ce qui précède la première entité", () => {
    expect(lire("8 perdu 0 LINE 10 0 20 0 11 1 21 1").couches).toHaveLength(1);
  });

  it("lit les valeurs malgré les espaces qui les bordent", () => {
    const s = lireDxf("  0\n SECTION \n  2\nENTITIES\n  0\n LINE \n 10\n 3 \n  0\nENDSEC\n");
    expect(s.traits[0].points).toEqual([3, 0, 0, 0]);
  });

  it("coupe un dessin trop chargé et le dit", () => {
    const l = "0 LINE 10 0 20 0 11 1 21 1";
    const trois = lireDxf(dxf({ ENTITIES: `${l} ${l} ${l}` }), 2);
    expect(trois.traits).toHaveLength(2);
    expect(trois.remarques).toEqual(["Dessin coupé à 2 traits."]);
    expect(lireDxf(dxf({ ENTITIES: `${l} ${l}` }), 2).remarques).toEqual([]);
    expect(lireDxf(dxf({ ENTITIES: `${l} ${l}` }), 1).remarques).toEqual(["Dessin coupé à 1 trait."]);
  });

  it("rend les couleurs du fichier dans celles du thème", () => {
    const cas: [number, string][] = [
      [1, "serie-8"], [2, "serie-4"], [3, "serie-6"], [4, "serie-3"], [5, "serie-1"], [6, "serie-5"], [7, "text"], [0, "text"], [256, "text"], [-1, "serie-8"],
      [8, "text-dim"], [9, "text-dim"], [249, "serie-8"], [250, "text-dim"], [254, "text-dim"], [255, "text"],
      [10, "serie-8"], [19, "serie-8"], [20, "serie-2"], [30, "serie-2"], [40, "serie-4"], [60, "serie-6"], [110, "serie-3"], [140, "serie-1"], [180, "serie-7"], [200, "serie-5"], [240, "serie-8"],
    ];
    for (const [n, j] of cas) expect(jetonAci(n), String(n)).toBe(j);
  });
});

describe("les entités", () => {
  it("une ligne, l'axe y retourné", () => {
    const s = lire("0 LINE 10 1 20 2 11 3 21 4");
    expect(s.traits).toEqual([{ couche: 0, points: [1, -2, 3, -4] }]);
    expect(s.accroches).toEqual([1, -2, 3, -4]);
  });

  it("un cercle et un arc, dans le sens du fichier", () => {
    const c = lire("0 CIRCLE 10 5 20 5 40 2");
    proche(bouts(c.traits[0].points), [7, -5, 7, -5]);
    proche(c.accroches, [5, -5, 7, -5, 5, -7, 3, -5, 5, -3]);
    const a = lire("0 ARC 10 0 20 0 40 1 50 90 51 0");
    proche(bouts(a.traits[0].points), [0, -1, 1, 0]);
    expect(a.traits[0].points).toHaveLength(2 * 69);
    proche(a.accroches, [0, 0, 0, -1, 1, 0]);
    const quart = lire("0 ARC 10 0 20 0 40 1 50 0 51 90").traits[0].points;
    proche(bouts(quart), [1, 0, 0, -1]);
    expect(Math.min(...quart)).toBeGreaterThan(-1.001);
    expect(quart).toHaveLength(2 * 24);
    // D'un angle à lui-même : le tour entier.
    expect(lire("0 ARC 10 0 20 0 40 1 50 90 51 90").traits[0].points).toHaveLength(2 * 91);
  });

  it("une ellipse, entière ou en partie", () => {
    const e = lire("0 ELLIPSE 10 1 20 1 11 0 21 4 40 0.5 41 0 42 1.5707963267948966");
    proche(bouts(e.traits[0].points), [1, -5, -1, -1]);
    proche(e.accroches, [1, -1]);
    const entiere = lire("0 ELLIPSE 10 0 20 0 11 2 21 0").traits[0].points;
    proche(bouts(entiere), [2, 0, 2, 0]);
    expect(Math.min(...entiere.filter((_, i) => i % 2))).toBeCloseTo(-2, 2);
    const long = (a0: number, a1: number) => lire(`0 ELLIPSE 10 0 20 0 11 2 21 0 41 ${a0} 42 ${a1}`).traits[0].points.length / 2;
    // De 3 à 1 radian : 245 degrés par le chemin du fichier, un tous les 4.
    expect(long(3, 1)).toBe(63);
    expect(long(1, 3)).toBe(30);
    expect(long(1, 1)).toBe(91);
  });

  it("une polyligne, ouverte ou fermée, avec ses arcs", () => {
    const o = lire("0 LWPOLYLINE 90 3 70 0 10 0 20 0 10 2 20 0 10 2 20 2");
    expect(o.traits).toEqual([{ couche: 0, points: [0, 0, 2, 0, 2, -2], ferme: false }]);
    proche(o.accroches, [0, 0, 2, 0, 2, -2]);
    const f = lire("0 LWPOLYLINE 70 1 42 9 20 9 10 0 20 0 42 1 10 2 20 0").traits[0];
    expect(f.ferme).toBe(true);
    // La courbure 1 est un demi-cercle, à droite du trajet : il passe par (1, -1).
    expect(Math.max(...f.points.filter((_, i) => i % 2))).toBeCloseTo(1, 2);
    const v = lire("0 POLYLINE 66 1 70 1 0 VERTEX 10 0 20 0 42 0 0 VERTEX 10 9 20 9 70 16 0 VERTEX 10 4 20 0 0 SEQEND 0 LINE 10 0 20 0 11 1 21 1");
    expect(v.traits.map((t) => t.points)).toEqual([[0, 0, 4, 0], [0, 0, 1, -1]]);
    expect(v.traits[0].ferme).toBe(true);
    expect(v.remarques).toEqual([]);
    // Un sommet perdu ne compte pas ; une largeur n'est pas une courbure.
    expect(lire("0 VERTEX 10 5 20 5 0 LINE 10 0 20 0 11 1 21 1 0 VERTEX 10 5 20 5").traits).toHaveLength(1);
    expect(lire("0 LWPOLYLINE 70 0 10 0 20 0 40 5 41 5 10 2 20 0").traits[0].points).toEqual([0, 0, 2, 0]);
    expect(() => lire("0 LWPOLYLINE 10 1 20 1")).toThrow("rien que Binome");
  });

  it("calcule les côtés courbes", () => {
    const demi = polyligne([[0, 0, 1], [2, 0, 0]], false);
    proche(bouts(demi), [0, 0, 2, 0]);
    expect(Math.min(...demi.filter((_, i) => i % 2))).toBeCloseTo(-1, 2);
    const inverse = polyligne([[0, 0, -1], [2, 0, 0]], false);
    expect(Math.max(...inverse.filter((_, i) => i % 2))).toBeCloseTo(1, 2);
    // Un quart de cercle de rayon 1 autour de (0, 0), de (1, 0) à (0, 1).
    const quart = polyligne([[1, 0, Math.tan(Math.PI / 8)], [0, 1, 0]], false);
    for (let i = 0; i < quart.length; i += 2) expect(Math.hypot(quart[i], quart[i + 1])).toBeCloseTo(1, 2);
    // Le même autour de (3, 4) : dans son quart, sans répéter ses bouts.
    const loin = polyligne([[4, 4, Math.tan(Math.PI / 8)], [3, 5, 0]], false);
    expect(loin).toHaveLength(2 * 24);
    for (let i = 0; i < loin.length; i += 2) {
      expect(Math.hypot(loin[i] - 3, loin[i + 1] - 4)).toBeCloseTo(1, 6);
      expect(Math.min(loin[i] - 3, loin[i + 1] - 4)).toBeGreaterThan(-1e-9);
      if (i) expect(loin[i]).toBeLessThan(loin[i - 2]);
    }
    // Le dernier côté ne compte que fermé ; deux points confondus ne font rien.
    expect(polyligne([[0, 0, 0], [2, 0, 1]], false)).toEqual([0, 0, 2, 0]);
    expect(polyligne([[0, 0, 0], [2, 0, 1]], true).length).toBeGreaterThan(20);
    expect(polyligne([[1, 1, 1], [1, 1, 0]], false)).toEqual([1, 1, 1, 1]);
  });

  it("une spline passe par ses bouts et suit ses points", () => {
    // Une Bézier de degré 2 : son milieu est (1, 1).
    const s = spline(2, [0, 0, 0, 1, 1, 1], [[0, 0], [1, 2], [2, 0]], []);
    proche(bouts(s), [0, 0, 2, 0]);
    expect(s).toHaveLength(2 * 25);
    proche(s.slice(24, 26), [1, 1]);
    // Avec des poids : un quart de cercle exact.
    const q = spline(2, [0, 0, 0, 1, 1, 1], [[1, 0], [1, 1], [0, 1]], [1, Math.SQRT1_2, 1]);
    for (let i = 0; i < q.length; i += 2) expect(Math.hypot(q[i], q[i + 1])).toBeCloseTo(1, 6);
    // Un nœud intérieur : la courbe de degré 1 passe par chaque point.
    const l = spline(1, [0, 0, 1, 2, 2], [[0, 0], [1, 5], [2, 0]], []);
    proche(l.slice(24, 26), [1, 5]);
    expect(spline(3, [0, 1], [[0, 0], [1, 1]], [])).toEqual([0, 0, 1, 1]);
    // Contre la définition de Cox et de Boor, nœuds inégaux et départ quelconque.
    const base = (i: number, d: number, t: number, u: number[]): number => {
      if (d === 0) return u[i] <= t && t < u[i + 1] ? 1 : 0;
      const part = (a: number, b: number) => (b === 0 ? 0 : a / b);
      return part(t - u[i], u[i + d] - u[i]) * base(i, d - 1, t, u) + part(u[i + d + 1] - t, u[i + d + 1] - u[i + 1]) * base(i + 1, d - 1, t, u);
    };
    const pts: [number, number][] = [[0, 0], [1, 4], [3, -1], [6, 2], [7, 0]];
    for (const [degre, u] of [[2, [2, 2, 2, 3, 5, 9, 9, 9]], [3, [1, 1, 1, 1, 4, 6, 6, 6, 6]]] as [number, number[]][]) {
      const courbe = spline(degre, u, pts, []);
      expect(courbe).toHaveLength(2 * 49);
      for (let s = 0; s < 48; s++) {
        const t = u[degre] + ((u[5] - u[degre]) * s) / 48;
        const somme = (c: 0 | 1) => pts.reduce((a, p, i) => a + p[c] * base(i, degre, t, u), 0);
        proche(courbe.slice(2 * s, 2 * s + 2), [somme(0), somme(1)]);
      }
    }
    // Deux points font une droite ; un seul, ou des nœuds manquants, restent tels quels.
    expect(spline(1, [0, 0, 1, 1], [[0, 0], [1, 1]], [])).toHaveLength(2 * 13);
    expect(spline(1, [0, 0, 1], [[5, 6]], [])).toEqual([5, 6]);
    expect(spline(1, [0, 0, 1], [[0, 0], [1, 1]], [])).toEqual([0, 0, 1, 1]);
    // Des nœuds tous confondus ne donnent pas de NaN.
    expect(spline(1, [0, 0, 0, 0], [[0, 0], [1, 1]], []).every(Number.isFinite)).toBe(true);
    const d = lire("0 SPLINE 71 2 40 0 40 0 40 0 40 1 40 1 40 1 10 0 20 0 10 1 20 2 10 2 20 0");
    proche(d.traits[0].points.slice(24, 26), [1, -1]);
    proche(d.accroches, [0, 0, 2, 0]);
    expect(lire("0 SPLINE 71 3 11 0 21 0 11 1 21 3").traits[0].points).toEqual([0, 0, 1, -3]);
    expect(() => lire("0 SPLINE 71 3 11 0 21 0")).toThrow("rien que Binome");
  });

  it("une surface pleine remet ses coins dans l'ordre, un point n'est qu'une accroche", () => {
    const s = lire("0 SOLID 10 0 20 0 11 1 21 0 12 0 22 1 13 1 23 1 0 3DFACE 10 0 20 0 11 1 21 0 12 1 22 1 13 0 23 1 0 SOLID 10 0 20 0 11 1 21 0 12 0 22 1 0 POINT 10 7 20 8");
    expect(s.traits).toEqual([
      { couche: 0, points: [0, 0, 1, 0, 1, -1, 0, -1], ferme: true, plein: true },
      { couche: 0, points: [0, 0, 1, 0, 1, -1, 0, -1], ferme: true, plein: false },
      { couche: 0, points: [0, 0, 1, 0, 0, -1, 0, -1], ferme: true, plein: true },
    ]);
    expect(s.accroches).toEqual([7, -8]);
    expect(lire("0 TRACE 10 0 20 0 11 1 21 0 12 0 22 1").traits[0].plein).toBe(true);
  });

  it("un texte, son angle et son alignement", () => {
    const [t] = lire("0 TEXT 10 1 20 2 40 3 1 Trou_%%c5_%%p0,1_45%%d_%%uX 50 30").textes;
    expect(t).toMatchObject({ couche: 0, texte: "Trou ⌀5 ±0,1 45° X", ancre: "start", ligne: "alphabetic" });
    proche([t.x, t.y, t.taille, t.angle!], [1, -2, 3, -30]);
    const [c] = lire("0 TEXT 10 1 20 2 40 3 1 A 72 1 73 2 11 9 21 8").textes;
    expect(c).toMatchObject({ x: 9, y: -8, ancre: "center", ligne: "middle" });
    expect(lire("0 TEXT 10 1 20 2 1 A 72 2 11 9 21 8").textes[0]).toMatchObject({ x: 9, ancre: "end", ligne: "alphabetic", taille: 1 });
    expect(lire("0 TEXT 10 1 20 2 1 A 72 4 11 9 21 8").textes[0]).toMatchObject({ x: 9, ancre: "center", ligne: "middle" });
    expect(lire("0 TEXT 10 1 20 2 1 A 72 5 11 9 21 8").textes[0].ancre).toBe("start");
    expect(lire("0 TEXT 10 1 20 2 1 A 73 3 11 9 21 8").textes[0]).toMatchObject({ x: 9, ligne: "top" });
    expect(lire("0 TEXT 10 1 20 2 1 A 11 9 21 8").textes[0].x).toBe(1);
    expect(lire("0 TEXT 10 1 20 2 1 A 72 1").textes[0].x).toBe(1);
    expect(lire("0 ATTRIB 10 1 20 2 1 A").textes[0].texte).toBe("A");
    expect(() => lire("0 TEXT 10 1 20 2 1 _")).toThrow("rien que Binome");
    expect(() => lire("0 TEXT 10 1 20 2")).toThrow("rien que Binome");
  });

  it("un texte à plusieurs lignes, sans ses mises en forme", () => {
    expect(texteMtext("{\\fArial|b1;Gras} \\H2.5x;grand\\Pdeux\\~mots \\LS\\l \\S1/2; \\S10#25; \\U+00E9 \\\\ \\{x\\}")).toEqual(["Gras grand", "deux mots S 1/2 10/25 é \\ {x}"]);
    const s = lire("0 MTEXT 10 0 20 0 40 10 71 1 3 un\\P 1 deux").textes;
    expect(s.map((t) => [t.texte, t.ligne, t.ancre])).toEqual([["un", "top", "start"], ["deux", "top", "start"]]);
    proche(s.flatMap((t) => [t.x, t.y]), [0, 0, 0, 16]);
    const m = lire("0 MTEXT 10 0 20 0 40 10 71 5 1 un\\P\\Ptrois").textes;
    expect(m.map((t) => [t.texte, t.ligne, t.ancre])).toEqual([["un", "middle", "center"], ["trois", "middle", "center"]]);
    proche(m.map((t) => t.y), [-16, 16]);
    expect(lire("0 MTEXT 10 0 20 0 1 un\\P\\~\\Ptrois").textes.map((t) => t.texte)).toEqual(["un", "trois"]);
    const b = lire("0 MTEXT 10 0 20 0 40 10 71 9 1 un\\Pdeux 11 0 21 1").textes;
    expect(b.map((t) => [t.ligne, t.ancre])).toEqual([["alphabetic", "end"], ["alphabetic", "end"]]);
    expect(b[0].angle).toBeCloseTo(-90, 6);
    proche(b.flatMap((t) => [t.x, t.y]), [-16, 0, 0, 0]);
    expect(lire("0 MTEXT 10 0 20 0 40 1 50 45 1 x").textes[0].angle).toBeCloseTo(-45, 6);
  });
});

describe("les blocs", () => {
  const BLOCKS = "0 BLOCK 2 Vis 10 1 20 1 0 LINE 8 0 10 1 20 1 11 2 21 1 0 LINE 8 Axe 10 1 20 1 11 1 21 2 0 ATTDEF 1 x 0 TEXT 10 1 20 1 40 2 1 M8 0 ENDBLK 0 LINE 10 0 20 0 11 9 21 9";

  it("une insertion place, tourne, étire et répète son bloc", () => {
    const s = lire("0 INSERT 2 VIS 8 Pièces 10 10 20 20 41 2 42 3 50 90", { BLOCKS });
    // La couche 0 du bloc devient celle de l'insertion.
    expect(s.traits.map((t) => s.couches[t.couche].nom)).toEqual(["Pièces", "Axe"]);
    proche(s.traits[0].points, [10, -20, 10, -22]);
    proche(s.traits[1].points, [10, -20, 7, -20]);
    expect(s.remarques).toEqual([]);
    // Un texte grandit avec son bloc.
    expect(s.textes[0].taille).toBeCloseTo(6, 9);
    const g = lire("0 INSERT 2 Vis 10 0 20 0 70 2 71 3 44 5 45 7", { BLOCKS });
    expect(g.traits).toHaveLength(12);
    proche(g.traits.at(-2)!.points, [5, -14, 6, -14]);
    proche(lire("0 INSERT 2 Vis 10 3 20 0 230 -1", { BLOCKS }).traits[0].points, [-3, 0, -4, 0]);
  });

  it("une cote est un bloc déjà placé ; un bloc absent ou sans fin ne bloque rien", () => {
    proche(lire("0 DIMENSION 2 Vis 10 50 20 50", { BLOCKS }).traits[0].points, [0, 0, 1, 0]);
    expect(() => lire("0 INSERT 2 Absent 10 0 20 0", { BLOCKS })).toThrow("rien que Binome");
    const s = lire("0 INSERT 2 Moi 10 0 20 0", { BLOCKS: "0 BLOCK 2 Moi 10 0 20 0 0 LINE 10 0 20 0 11 1 21 0 0 INSERT 2 Moi 10 1 20 0 0 ENDBLK" });
    expect(s.traits).toHaveLength(12);
  });

  it("laisse l'espace papier et l'invisible ; une extrusion vers le bas est en miroir", () => {
    const l = "0 LINE 10 0 20 0 11 1 21 1";
    expect(lire(`${l} 67 1 ${l} 60 1 ${l}`).traits).toHaveLength(1);
    proche(lire("0 CIRCLE 10 5 20 5 40 2 230 -1").accroches.slice(0, 2), [-5, -5]);
    proche(lire("0 CIRCLE 10 5 20 5 40 2 230 0").accroches.slice(0, 2), [5, -5]);
    for (const e of ["ELLIPSE 10 5 20 5 11 1 21 0", "POINT 10 5 20 5", "SPLINE 11 5 21 5 11 9 21 9"]) proche(lire(`0 LINE 0 ${e} 230 -1`).accroches.slice(4, 6), [5, -5]);
    proche(lire("0 INSERT 2 Vis 10 3 20 0 230 0", { BLOCKS }).traits[0].points, [3, 0, 4, 0]);
    proche(lire("0 LINE 10 5 20 5 11 6 21 6 230 -1").traits[0].points, [5, -5, 6, -6]);
  });
});
