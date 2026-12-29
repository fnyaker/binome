// @vitest-environment node
import { describe, expect, it } from "vitest";

import {
  type Bloc,
  type Choix,
  appliquerBlocs,
  blocs,
  changements,
  compterLignes,
  fusionner,
  lignes,
  clesConflits,
  mots,
  rangees,
  rejeter,
  resoudre,
} from "./differences";

const t = (s: string) => s.split("").join("\n");
const d = (a: string, b: string) => blocs(lignes(t(a)), lignes(t(b)));
const b = (a0: number, a1: number, b0: number, b1: number): Bloc => ({ a0, a1, b0, b1 });

/** Rejoue les blocs : ils doivent toujours mener d'un texte à l'autre. */
const rejoue = (a: string, c: string) => appliquerBlocs(a, c, blocs(lignes(a), lignes(c)));

describe("blocs d'une différence", () => {
  it("trouve ce qui est ajouté, retiré et remplacé", () => {
    expect(d("abc", "abc")).toEqual([]);
    expect(d("abc", "abxc")).toEqual([b(2, 2, 2, 3)]);
    expect(d("abc", "ac")).toEqual([b(1, 2, 1, 1)]);
    expect(d("abc", "axc")).toEqual([b(1, 2, 1, 2)]);
    expect(d("abcdef", "xbcdey")).toEqual([b(0, 1, 0, 1), b(5, 6, 5, 6)]);
    expect(d("abcdef", "abcdefgh")).toEqual([b(6, 6, 6, 8)]);
    expect(d("cdef", "abcdef")).toEqual([b(0, 0, 0, 2)]);
  });

  it("garde les lignes communes au milieu de grands changements", () => {
    // L'exemple de Myers : 5 lignes en tout, pas plus.
    const l = d("abcabba", "cbabac");
    expect(compterLignes(l)).toEqual({ plus: 2, moins: 3 });
    expect(rejoue(t("abcabba"), t("cbabac"))).toBe(t("cbabac"));
    expect(d("1a2b3c4", "5a6b7c8")).toEqual([b(0, 1, 0, 1), b(2, 3, 2, 3), b(4, 5, 4, 5), b(6, 7, 6, 7)]);
  });

  it("mène toujours d'un texte à l'autre, sans détour inutile", () => {
    // Des textes tirés d'un petit générateur, toujours les mêmes.
    let g = 7;
    const tirer = (n: number) => (g = (g * 48271) % 2147483647) % n;
    const lcs = (x: string, y: string) => {
      const m = Array.from({ length: x.length + 1 }, () => new Array<number>(y.length + 1).fill(0));
      for (let i = 1; i <= x.length; i++)
        for (let j = 1; j <= y.length; j++)
          m[i][j] = x[i - 1] === y[j - 1] ? m[i - 1][j - 1] + 1 : Math.max(m[i - 1][j], m[i][j - 1]);
      return m[x.length][y.length];
    };
    for (let essai = 0; essai < 300; essai++) {
      const mot = () => Array.from({ length: 1 + tirer(12) }, () => "abcd"[tirer(4)]).join("");
      const [x, y] = [mot(), mot()];
      const l = d(x, y);
      expect(rejoue(t(x), t(y)), `${x} -> ${y}`).toBe(t(y));
      const { plus, moins } = compterLignes(l);
      expect(plus + moins, `${x} -> ${y}`).toBe(x.length + y.length - 2 * lcs(x, y));
      // Deux blocs qui se touchent n'en font qu'un.
      for (let i = 1; i < l.length; i++) expect(l[i].a0).toBeGreaterThan(l[i - 1].a1);
    }
  });

  it("deux textes trop différents font un seul bloc, vite", () => {
    const a = Array.from({ length: 9000 }, (_, i) => `a${i}`);
    const c = Array.from({ length: 9000 }, (_, i) => `b${i}`);
    expect(blocs(["x", ...a, "y"], ["x", ...c, "y"])).toEqual([b(1, 9001, 1, 9001)]);
  });

  it("dit la fin de ligne ajoutée à la fin du fichier", () => {
    expect(blocs(lignes("a"), lignes("a\n"))).toEqual([b(1, 1, 1, 2)]);
    expect(rejoue("a", "a\n")).toBe("a\n");
    expect(rejoue("", "x\ny\n")).toBe("x\ny\n");
    expect(rejoue("x\ny\n", "")).toBe("");
  });
});

describe("rejeter un bloc", () => {
  const avant = "un\ndeux\ntrois\nquatre\ncinq\n";
  const apres = "un\nDEUX\ntrois\nquatre\ncinq\nsix\n";
  const l = blocs(lignes(avant), lignes(apres));

  it("remet l'avant de ce bloc, et de lui seul", () => {
    expect(l).toHaveLength(2);
    expect(rejeter(avant, apres, l, [0])).toBe("un\ndeux\ntrois\nquatre\ncinq\nsix\n");
    expect(rejeter(avant, apres, l, [1])).toBe("un\nDEUX\ntrois\nquatre\ncinq\n");
    expect(rejeter(avant, apres, l, [])).toBe(apres);
    expect(rejeter(avant, apres, l, [1, 0])).toBe(avant);
  });
});

describe("rangées à l'écran", () => {
  const avant = lignes(t("abcdefghijklmnop"));
  const apres = lignes(t("abcdefXhijklmnop"));
  const l = blocs(avant, apres);
  const vue = (contexte: number, deplies: number[] = []) =>
    rangees(avant, apres, l, contexte, new Set(deplies)).map((r) =>
      r.t === "pli" ? `… ${r.de}-${r.a}` : r.t === "bloc" ? `# ${r.bloc}` : `${{ egal: " ", moins: "-", plus: "+" }[r.t]}${r.texte} ${r.a ?? "_"} ${r.b ?? "_"}`,
    );

  it("montre le bloc avec son contexte et replie le reste", () => {
    expect(vue(2)).toEqual(["… 0-4", " e 5 5", " f 6 6", "# 0", "-g 7 _", "+X _ 7", " h 8 8", " i 9 9", "… 9-16"]);
  });

  it("déplie ce que l'humain demande", () => {
    expect(vue(2, [0]).slice(0, 5)).toEqual([" a 1 1", " b 2 2", " c 3 3", " d 4 4", " e 5 5"]);
    expect(vue(2, [9]).at(-1)).toBe(" p 16 16");
  });

  it("ne replie pas une ligne seule : le repli prendrait sa place", () => {
    expect(vue(5)).toEqual([" a 1 1", ...vue(5).slice(1)]);
    expect(vue(5).filter((x) => x.startsWith("…"))).toEqual(["… 12-16"]);
  });

  it("ne montre pas la ligne vide après la dernière fin de ligne", () => {
    const x = lignes("a\nb\n");
    const y = lignes("a\nc\n");
    const r = rangees(x, y, blocs(x, y), 3, new Set());
    expect(r.map((v) => v.t)).toEqual(["egal", "bloc", "moins", "plus"]);
    // Elle se dit quand c'est elle qui change, sinon le bloc serait vide.
    const z = lignes("a\nb");
    expect(rangees(z, x, blocs(z, x), 3, new Set()).map((v) => v.t)).toEqual(["egal", "egal", "bloc", "plus"]);
  });

  it("décale les numéros après un ajout", () => {
    const x = lignes(t("ab"));
    const y = lignes(t("aZb"));
    expect(rangees(x, y, blocs(x, y), 3, new Set())).toEqual([
      { t: "egal", texte: "a", a: 1, b: 1 },
      { t: "bloc", bloc: 0 },
      { t: "plus", texte: "Z", a: null, b: 2, bloc: 0 },
      { t: "egal", texte: "b", a: 2, b: 3 },
    ]);
  });
});

describe("mots changés d'une ligne", () => {
  it("cerne ce qui change entre deux lignes proches", () => {
    expect(mots("let total = 12;", "let total = 1234;")).toEqual({ avant: [12, 14], apres: [12, 16] });
    expect(mots("foo(a)", "foo(a, b)")).toEqual({ avant: [5, 5], apres: [5, 8] });
    expect(mots("const nom = x", "const nombre = x")).toEqual({ avant: [6, 9], apres: [6, 12] });
  });

  it("ne dit rien de deux lignes sans rapport ou pareilles", () => {
    expect(mots("alpha", "beta()")).toBeNull();
    expect(mots("pareil", "pareil")).toBeNull();
    // Le retrait seul ne fait pas un rapport.
    expect(mots("    alpha", "    betas()")).toBeNull();
  });
});

describe("changements à appliquer à un éditeur", () => {
  const applique = (a: string, c: string) => {
    let s = a;
    for (const x of changements(a, c).reverse()) s = s.slice(0, x.from) + x.insert + s.slice(x.to);
    return s;
  };

  it("ne touche que ce qui change", () => {
    expect(changements("a\nb\nc\n", "a\nX\nc\n")).toEqual([{ from: 2, to: 4, insert: "X\n" }]);
    expect(changements("a\nb", "a\nb\nc")).toEqual([{ from: 3, to: 3, insert: "\nc" }]);
    expect(changements("a\nb", "a")).toEqual([{ from: 1, to: 3, insert: "" }]);
    expect(changements("pareil", "pareil")).toEqual([]);
  });

  it.each([
    ["", "a"],
    ["a", ""],
    ["a\n", "a"],
    ["a", "a\n"],
    ["x\ny", "y"],
    ["a\nb\nc", "z\nb\ny\nw"],
    ["a\nb\nc\n", "c\nb\na\n"],
    ["a\nb\n", "a\n"],
  ])("%j devient %j", (a, c) => expect(applique(a, c)).toBe(c));
});

describe("fusion à trois", () => {
  const base = "un\ndeux\ntrois\nquatre\ncinq\nsix\n";
  const sans = (s: string, x: string, y: string) => s.replace(x, y);

  it("prend les changements de chacun quand ils ne se touchent pas", () => {
    const m = fusionner(base, sans(base, "un", "UN"), sans(base, "six", "SIX"));
    expect(m.conflits).toBe(0);
    expect(resoudre(m, [])).toBe("UN\ndeux\ntrois\nquatre\ncinq\nSIX\n");
  });

  it("prend une fois le même changement fait des deux côtés", () => {
    const m = fusionner(base, sans(base, "deux", "2"), sans(base, "deux", "2"));
    expect(m.conflits).toBe(0);
    expect(resoudre(m, [])).toBe(sans(base, "deux", "2"));
  });

  it("laisse choisir quand les deux ont changé la même ligne", () => {
    const m = fusionner(base, sans(base, "trois", "toi"), sans(base, "trois", "agent"));
    expect(m.conflits).toBe(1);
    expect(m.morceaux).toEqual([
      { t: "commun", lignes: ["un", "deux"] },
      { t: "conflit", rang: 0, base: ["trois"], mien: ["toi"], disque: ["agent"] },
      { t: "commun", lignes: ["quatre", "cinq", "six", ""] },
    ]);
    const avec = (c: Choix) => resoudre(m, [c]);
    expect(avec("mien")).toBe(sans(base, "trois", "toi"));
    expect(avec("disque")).toBe(sans(base, "trois", "agent"));
    expect(avec("deux")).toBe(sans(base, "trois", "agent\ntoi"));
    // Pas encore choisi : rien à enregistrer.
    expect(resoudre(m, [])).toBeNull();
  });

  it("reconnaît un passage à son contenu, où qu'il soit", () => {
    const cles = (mien: string, disque: string) => clesConflits(fusionner("a\nb\na\n", mien, disque));
    const [un] = cles("X\nb\na\n", "Y\nb\na\n");
    expect(cles("a\nb\na\n", "Y\nb\na\n")).toEqual([]);
    expect(cles("X\nb\na\n", "Z\nb\na\n")).not.toEqual([un]);
    expect(cles("W\nb\na\n", "Y\nb\na\n")).not.toEqual([un]);
    // Deux passages pareils se choisissent chacun.
    const deux = cles("X\nb\nX\n", "Y\nb\nY\n");
    expect(deux[0]).toBe(un);
    expect(new Set(deux).size).toBe(2);
  });

  it("deux ajouts au même endroit sont un conflit", () => {
    const m = fusionner("a\nb\n", "a\nX\nb\n", "a\nY\nb\n");
    expect(m.conflits).toBe(1);
    expect(m.morceaux[1]).toEqual({ t: "conflit", rang: 0, base: [], mien: ["X"], disque: ["Y"] });
  });

  it("réunit des changements qui se chevauchent, et numérote les conflits", () => {
    const m = fusionner(t("abcdefgh"), t("aBCdefGh"), t("abYZefHh"));
    expect(m.conflits).toBe(2);
    expect(m.morceaux).toEqual([
      { t: "commun", lignes: ["a"] },
      { t: "conflit", rang: 0, base: ["b", "c", "d"], mien: ["B", "C", "d"], disque: ["b", "Y", "Z"] },
      { t: "commun", lignes: ["e", "f"] },
      { t: "conflit", rang: 1, base: ["g"], mien: ["G"], disque: ["H"] },
      { t: "commun", lignes: ["h"] },
    ]);
    expect(resoudre(m, ["mien", undefined])).toBeNull();
    expect(resoudre(m, ["mien", "disque"])).toBe(t("aBCdefHh"));
  });

  it("un ajout d'un côté et une ligne changée plus loin de l'autre ne se gênent pas", () => {
    const m = fusionner(t("abcd"), t("aXbcd"), t("abcD"));
    expect(m.conflits).toBe(0);
    expect(resoudre(m, [])).toBe(t("aXbcD"));
  });

  it("un changement d'un seul côté passe sans question", () => {
    expect(resoudre(fusionner(base, base, "autre\n"), [])).toBe("autre\n");
    expect(resoudre(fusionner(base, "autre\n", base), [])).toBe("autre\n");
    expect(resoudre(fusionner(base, base, base), [])).toBe(base);
  });
});

describe("aux bords", () => {
  it("les mots changés : la fin d'un mot commune ne le coupe pas", () => {
    expect(mots("let x = chaton;", "let x = raton;")).toEqual({ avant: [8, 14], apres: [8, 13] });
    expect(mots("f xa;", "f a;")).toEqual({ avant: [2, 4], apres: [2, 3] });
    expect(mots("f a;", "f xa;")).toEqual({ avant: [2, 3], apres: [2, 4] });
  });

  it("les mots changés : un début et une fin qui se recouvrent comptent une fois", () => {
    expect(mots("((", "(((")).toEqual({ avant: [2, 2], apres: [2, 3] });
    expect(mots("(1)", "(2)")).toEqual({ avant: [1, 2], apres: [1, 2] });
    expect(mots("x)", "y)")).toEqual({ avant: [0, 1], apres: [0, 1] });
    expect(mots("x  ", "y  ")).toBeNull();
  });

  it("deux lignes inchangées de trop se replient", () => {
    const [a, b] = [["a", "b", "x"], ["a", "b", "y"]];
    expect(rangees(a, b, blocs(a, b), 0, new Set())[0]).toMatchObject({ t: "pli", de: 0, a: 2 });
  });

  it("une fusion n'a ni morceau vide ni morceaux communs à la suite", () => {
    const f = fusionner("a\nb\nc\nd\ne", "X\nb\nX\nd\nE", "Y\nb\nY\nd\ne");
    expect(f.morceaux.map((m) => (m.t === "commun" ? m.lignes : m.rang))).toEqual([0, ["b"], 1, ["d", "E"]]);
  });

  it("un côté qui commence comme l'autre reste un conflit", () => {
    expect(fusionner("o", "a", "a\nb").conflits).toBe(1);
    expect(fusionner("o", "a\nb", "a").conflits).toBe(1);
  });

  it("un ajout plus haut sur le disque ne décale pas le conflit", () => {
    const c = fusionner("a\nb\nc", "a\nb\nM", "N\na\nb\nD").morceaux.at(-1);
    expect(c).toMatchObject({ t: "conflit", mien: ["M"], disque: ["D"] });
  });
});
