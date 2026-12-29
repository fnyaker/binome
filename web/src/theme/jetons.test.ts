// @vitest-environment node
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

import {
  NomTheme,
  THEMES,
  contraste,
  corrigerAccent,
  couleur,
  estAccent,
  evaluer,
  hex,
  lireJetons,
  luminance,
  melanger,
  separer,
  superposer,
  versHex,
} from "./jetons";

const CSS = readFileSync("src/theme/jetons.css", "utf8");
const J = lireJetons(CSS);
const c = (nom: string, t: NomTheme) => couleur(J, nom, t);

describe("lecture des jetons", () => {
  it("lit les propriétés personnalisées, première définition gardée, commentaires ignorés", () => {
    const j = lireJetons(`/* --x: #ffffff; */
      :root { --a: #010203; --b-c: light-dark(var(--a), #fff);
        --d: 1px 2px; }
      @media (x) { :root { --a: #999999; } }`);
    expect(j.get("a")).toBe("#010203");
    expect(j.get("b-c")).toBe("light-dark(var(--a), #fff)");
    expect(j.get("d")).toBe("1px 2px");
    expect(j.has("x")).toBe(false);
    expect([...j.keys()]).toEqual(["a", "b-c", "d"]);
  });

  it("tolère espaces et commentaires autour des deux-points et dans la valeur", () => {
    const j = lireJetons(":root{--a:#abc; --b : #def; --c: #000 /* note */; --e: #111 ;}");
    expect(Object.fromEntries(j)).toEqual({ a: "#abc", b: "#def", c: "#000", e: "#111" });
  });

  it("lit les valeurs sur plusieurs lignes en un seul espace", () => {
    const j = lireJetons(":root{--m: light-dark(#000000,\n      #ffffff);}");
    expect(j.get("m")).toBe("light-dark(#000000, #ffffff)");
  });

  it("sépare les arguments au premier niveau seulement", () => {
    expect(separer("a, b(c, d), e")).toEqual(["a", "b(c, d)", "e"]);
    expect(separer(" x ")).toEqual(["x"]);
    expect(separer("f(g(h, i), j), k")).toEqual(["f(g(h, i), j)", "k"]);
  });
});

describe("couleurs", () => {
  it("lit et écrit l'hexadécimal", () => {
    expect(hex("#0c0C0b")).toEqual({ r: 12, g: 12, b: 11, a: 1 });
    expect(hex("#fff")).toEqual({ r: 255, g: 255, b: 255, a: 1 });
    expect(versHex({ r: 12, g: 254.6, b: 0, a: 1 })).toBe("#0cff00");
    expect(versHex({ r: -3, g: 300, b: 15, a: 1 })).toBe("#00ff0f");
    expect(hex(" #ffffff ")).toEqual({ r: 255, g: 255, b: 255, a: 1 });
    expect(() => hex("x#ffffff")).toThrow(/couleur/);
    expect(() => hex("#12")).toThrow(/couleur/);
    expect(() => hex("rouge")).toThrow(/rouge/);
  });

  it("calcule luminance et contraste comme WCAG 2.1", () => {
    expect(luminance(hex("#000000"))).toBe(0);
    expect(luminance(hex("#ffffff"))).toBeCloseTo(1, 6);
    // Seuil bas de la courbe sRGB : 10/255 est sous 0,04045, 11/255 au-dessus.
    expect(luminance(hex("#0a0a0a"))).toBeCloseTo(10 / 255 / 12.92, 9);
    expect(luminance(hex("#0b0b0b"))).toBeCloseTo(((11 / 255 + 0.055) / 1.055) ** 2.4, 9);
    expect(luminance(hex("#ff0000"))).toBeCloseTo(0.2126, 4);
    expect(luminance(hex("#00ff00"))).toBeCloseTo(0.7152, 4);
    expect(luminance(hex("#0000ff"))).toBeCloseTo(0.0722, 4);
    expect(contraste(hex("#000000"), hex("#ffffff"))).toBeCloseTo(21, 6);
    expect(contraste(hex("#ffffff"), hex("#000000"))).toBeCloseTo(21, 6);
    // Valeurs mesurées du guide (reference/neezer-tokens.md).
    expect(contraste(hex("#f1efe8"), hex("#0c0c0b"))).toBeCloseTo(17.0, 1);
    expect(contraste(hex("#d2ff3c"), hex("#f3f0e8"))).toBeCloseTo(1.02, 2);
  });

  it("mélange comme color-mix en sRGB, alpha prémultiplié", () => {
    const noir = hex("#000000");
    const blanc = hex("#ffffff");
    expect(melanger(blanc, noir, 0.25)).toEqual({ r: 63.75, g: 63.75, b: 63.75, a: 1 });
    const voile = melanger(noir, { r: 0, g: 0, b: 0, a: 0 }, 0.6);
    expect(voile).toEqual({ r: 0, g: 0, b: 0, a: 0.6 });
    const rouge = melanger(hex("#ff0000"), { r: 0, g: 0, b: 0, a: 0 }, 0.5);
    expect(rouge).toEqual({ r: 255, g: 0, b: 0, a: 0.5 });
    const rien = melanger({ r: 9, g: 9, b: 9, a: 0 }, { r: 0, g: 0, b: 0, a: 0 }, 0.5);
    expect(rien).toEqual({ r: 0, g: 0, b: 0, a: 0 });
    expect(superposer(voile, blanc)).toEqual({ r: 102, g: 102, b: 102, a: 1 });
    // Alpha prémultiplié : un rouge à moitié opaque pèse moitié moins.
    const demi = melanger({ r: 200, g: 0, b: 0, a: 0.5 }, noir, 0.5);
    expect(demi.a).toBe(0.75);
    expect(demi.r).toBeCloseTo(200 / 3, 9);
    expect(superposer(blanc, noir)).toEqual(blanc);
  });

  it("évalue hex, var(), light-dark() et color-mix() selon le thème", () => {
    const j = lireJetons(`:root{
      --p: #ffffff; --e: #000000;
      --r: light-dark(var(--p), var(--e));
      --m: color-mix(in srgb, var(--r) 25%, #808080);
      --n: color-mix(in srgb, #000000, var(--p) 40%);
      --t: color-mix(in srgb, var(--e) 50%, transparent);
      --o: color-mix(in srgb, var(--e), var(--p));
      --d: color-mix(in srgb, #ffffff 12.25%, #000000);
      --q: color-mix(in srgb, color-mix(in srgb, #000000 30%, #ffffff) 50%, #ffffff);
    }`);
    expect(evaluer("var(--r)", j, "papier")).toEqual(hex("#ffffff"));
    expect(evaluer("var(--r)", j, "encre")).toEqual(hex("#000000"));
    expect(versHex(couleur(j, "m", "papier"))).toBe("#a0a0a0");
    expect(versHex(couleur(j, "m", "encre"))).toBe("#606060");
    expect(versHex(couleur(j, "n", "encre"))).toBe("#666666");
    expect(couleur(j, "t", "encre")).toEqual({ r: 0, g: 0, b: 0, a: 0.5 });
    expect(versHex(couleur(j, "o", "encre"))).toBe("#808080");
    expect(versHex(couleur(j, "d", "encre"))).toBe("#1f1f1f");
    expect(versHex(couleur(j, "q", "encre"))).toBe("#d9d9d9");
    expect(evaluer(" #ffffff ", j, "encre")).toEqual(hex("#ffffff"));
    expect(evaluer("transparent", j, "encre")).toEqual({ r: 0, g: 0, b: 0, a: 0 });
    expect(() => evaluer("bleu", j, "encre")).toThrow(/non prise en charge : bleu/);
    expect(() => evaluer("0 var(--p)", j, "encre")).toThrow(/non prise en charge/);
    expect(() => evaluer("var(--p) 0", j, "encre")).toThrow(/non prise en charge/);
    expect(() => evaluer("var(--absent)", j, "encre")).toThrow(/^jeton absent : (--)?absent$/);
    expect(() => evaluer("rgb(0 0 0)", j, "encre")).toThrow(/rgb/);
  });
});

describe("accent propre", () => {
  it("n'accepte qu'une couleur #rrggbb", () => {
    for (const ok of ["#d2ff3c", "#00AAff"]) expect(estAccent(ok)).toBe(true);
    for (const bad of [null, undefined, "", "#fff", "d2ff3c", "#d2ff3c0", "#g2ff3c", "x#d2ff3c", "#d2ff3cx"])
      expect(estAccent(bad)).toBe(false);
  });

  it("garde un accent déjà lisible et choisit le texte le plus contrasté dessus", () => {
    const lime = corrigerAccent("#d2ff3c", J);
    expect(lime.surface).toBe("#d2ff3c");
    expect(lime.onAccent).toBe(J.get("encre-ground"));
    expect(lime.encre).toBe("#d2ff3c");
    expect(lime.ajuste.encre).toBe(false);
    // En clair, le citron vert est illisible : l'encre est assombrie.
    expect(lime.ajuste.papier).toBe(true);
    const bleuNuit = corrigerAccent("#1b2a6b", J);
    expect(bleuNuit.onAccent).toBe(J.get("papier-surface-1"));
    expect(bleuNuit.papier).toBe("#1b2a6b");
    expect(bleuNuit.ajuste.papier).toBe(false);
    expect(bleuNuit.ajuste.encre).toBe(true);
  });

  it.each(["#d2ff3c", "#1b2a6b", "#ff6b4a", "#000000", "#ffffff", "#7f7f7f", "#00ffff", "#0000ff", "#330000"])(
    "corrige %s à 4,5:1 sur chaque surface des deux thèmes (COL-04)",
    (accent) => {
      const a = corrigerAccent(accent, J);
      expect(contraste(hex(a.onAccent), hex(a.surface))).toBeGreaterThanOrEqual(4.5);
      for (const t of THEMES) {
        for (const s of ["ground", "surface-1", "surface-2"]) {
          expect(contraste(hex(a[t]), c(s, t)), `${t} ${s}`).toBeGreaterThanOrEqual(4.5);
        }
      }
    },
  );

  it("garde la teinte en éclaircissant par multiplication (COL-22)", () => {
    const a = corrigerAccent("#202a80", J);
    const e = hex(a.encre);
    // Bleu toujours dominant, rapport rouge/vert à peu près gardé.
    expect(e.b).toBeGreaterThan(e.r);
    expect(e.b).toBeGreaterThan(e.g);
    expect(e.r / e.g).toBeCloseTo(32 / 42, 1);
    // Assombrir garde aussi les proportions.
    const p = hex(corrigerAccent("#ffb74d", J).papier);
    expect(p.r / p.g).toBeCloseTo(255 / 183, 1);
    // Au plus juste : un pas de moins ne suffirait pas.
    const sombre = c("surface-2", "encre");
    expect(contraste(e, sombre)).toBeLessThan(4.5 * 1.15);
  });

  it("éclaircit vers le blanc quand la multiplication ne suffit pas (canal mort)", () => {
    const a = corrigerAccent("#000000", J);
    expect(a.ajuste.encre).toBe(true);
    const e = hex(a.encre);
    expect(e.r).toBe(e.g);
    expect(e.g).toBe(e.b);
    expect(e.r).toBeGreaterThan(100);
    expect(e.r).toBeLessThan(160);
  });
});

describe("contrastes des jetons (COL-05)", () => {
  const TEXTE = ["text", "text-dim", "accent-ink", "danger", "warning", "success"];
  const SURFACES = ["ground", "surface-1", "surface-2", "glass-1", "glass-thick"];

  it.each(THEMES)("%s : textes à 4,5:1 sur chaque surface", (t) => {
    for (const texte of TEXTE)
      for (const s of SURFACES) {
        const fond = superposer(c(s, t), c("ground", t));
        expect(contraste(c(texte, t), fond), `${texte} sur ${s}`).toBeGreaterThanOrEqual(4.5);
      }
  });

  it.each(THEMES)("%s : textes à 4,5:1 sur le verre translucide, au pire de ce qu'il couvre", (t) => {
    // Derrière un menu ou un dialogue : le fond, le texte, l'accent, le voile.
    const derriere = ["ground", "surface-2", "text", "accent-surface", "button-surface"].map((n) => c(n, t));
    for (const verre of ["glass-2", "glass-3"])
      for (const d of derriere)
        for (const texte of ["text", "text-dim"]) {
          const fond = superposer(c(verre, t), d);
          expect(contraste(c(texte, t), fond), `${texte} sur ${verre}`).toBeGreaterThanOrEqual(4.5);
        }
  });

  it.each(THEMES)("%s : texte sur les surfaces pleines (accent, bouton, états)", (t) => {
    for (const [fond, texte] of [
      ["accent-surface", "on-accent"],
      ["button-surface", "on-button"],
      ["danger", "on-danger"],
      ["warning", "on-warning"],
      ["success", "on-success"],
    ])
      expect(contraste(c(texte, t), c(fond, t)), `${texte} sur ${fond}`).toBeGreaterThanOrEqual(4.5);
  });

  it("les séries d'un graphique se voient sur leur carte et se distinguent", () => {
    const series = Array.from({ length: 8 }, (_, i) => `serie-${i + 1}`);
    // En Papier, quatre teintes sont pâles : d'où la légende et la vue en table.
    for (const [t, seuil] of [["encre", 3], ["papier", 1.9]] as [NomTheme, number][]) {
      for (const s of series) expect(contraste(c(s, t), superposer(c("surface-1", t), c("ground", t))), `${t} ${s}`).toBeGreaterThanOrEqual(seuil);
      expect(new Set(series.map((s) => versHex(c(s, t)))).size).toBe(8);
    }
  });

  it.each(THEMES)("%s : bordure de contrôle, anneau de focus et pastilles à 3:1", (t) => {
    const graphiques = ["line-strong", "accent-ink", ...Array.from({ length: 8 }, (_, i) => `presence-${i + 1}`)];
    for (const g of graphiques)
      for (const s of ["ground", "surface-1", "surface-2", "glass-1"])
        expect(contraste(c(g, t), superposer(c(s, t), c("ground", t))), `${g} sur ${s}`).toBeGreaterThanOrEqual(3);
  });

  it("Encre et Papier définissent les mêmes couleurs, chaque rôle a ses deux faces", () => {
    const noms = (prefixe: string) =>
      [...J.keys()].filter((k) => k.startsWith(prefixe)).map((k) => k.slice(prefixe.length));
    expect(noms("encre-")).toEqual(noms("papier-"));
    expect(noms("encre-").length).toBeGreaterThan(20);
    for (const v of J.values()) if (v.startsWith("light-dark(")) expect(separer(v.slice(11, -1))).toHaveLength(2);
  });

  it("les deux thèmes diffèrent bien (le sombre est sombre, le clair est clair)", () => {
    expect(luminance(c("ground", "encre"))).toBeLessThan(0.01);
    expect(luminance(c("ground", "papier"))).toBeGreaterThan(0.8);
    expect(versHex(c("accent-surface", "encre"))).toBe("#d2ff3c");
    expect(versHex(c("accent-ink", "papier"))).toBe(versHex(c("text", "papier")));
    expect(versHex(c("button-surface", "papier"))).toBe(versHex(c("text", "papier")));
  });
});
