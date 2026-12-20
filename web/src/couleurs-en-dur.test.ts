// @vitest-environment node
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

// Règle du thème (COL-01, MOT-18, SHP-15, docs/theme.md) : aucune couleur, aucune
// durée, aucun plan d'empilement écrit en dur hors du fichier de jetons. Une
// couleur s'écrit `var(--rôle)` ; seul web/src/theme/jetons.css porte des valeurs.
const JETONS = join("src", "theme", "jetons.css");

// Les 148 noms de couleurs CSS (transparent et currentColor restent permis).
const NOMS =
  "aliceblue antiquewhite aqua aquamarine azure beige bisque black blanchedalmond blue blueviolet brown " +
  "burlywood cadetblue chartreuse chocolate coral cornflowerblue cornsilk crimson cyan darkblue darkcyan " +
  "darkgoldenrod darkgray darkgreen darkgrey darkkhaki darkmagenta darkolivegreen darkorange darkorchid " +
  "darkred darksalmon darkseagreen darkslateblue darkslategray darkslategrey darkturquoise darkviolet " +
  "deeppink deepskyblue dimgray dimgrey dodgerblue firebrick floralwhite forestgreen fuchsia gainsboro " +
  "ghostwhite gold goldenrod gray green greenyellow grey honeydew hotpink indianred indigo ivory khaki " +
  "lavender lavenderblush lawngreen lemonchiffon lightblue lightcoral lightcyan lightgoldenrodyellow " +
  "lightgray lightgreen lightgrey lightpink lightsalmon lightseagreen lightskyblue lightslategray " +
  "lightslategrey lightsteelblue lightyellow lime limegreen linen magenta maroon mediumaquamarine " +
  "mediumblue mediumorchid mediumpurple mediumseagreen mediumslateblue mediumspringgreen mediumturquoise " +
  "mediumvioletred midnightblue mintcream mistyrose moccasin navajowhite navy oldlace olive olivedrab " +
  "orange orangered orchid palegoldenrod palegreen paleturquoise palevioletred papayawhip peachpuff peru " +
  "pink plum powderblue purple rebeccapurple red rosybrown royalblue saddlebrown salmon sandybrown " +
  "seagreen seashell sienna silver skyblue slateblue slategray slategrey snow springgreen steelblue tan " +
  "teal thistle tomato turquoise violet wheat white whitesmoke yellow yellowgreen";
const NOM = `(?<![-\\w])(?:${NOMS.split(" ").join("|")})(?![-\\w])`;

const HEX = /(?<![\w&])#[0-9a-fA-F]{3,8}(?![\w-])/;
const FONCTION = /(?<![-\w])(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color)\(/i;
// Dans une feuille de style : nom de couleur dans une valeur, durée, z-index.
const NOM_CSS = new RegExp(`:[^;{}]*${NOM}`, "i");
const DUREE_CSS = /:[^;{}]*(?<![-\w.])\d*\.?\d+m?s(?![-\w])/;
const PLAN_CSS = /z-index\s*:\s*-?\d/;
// Dans le code : une chaîne qui n'est qu'un nom de couleur, ou une propriété de
// style ou un attribut SVG de couleur qui en reçoit un.
const NOM_CODE = new RegExp(
  `["'\`]\\s*${NOM}\\s*["'\`]|(?:color|background|fill|stroke|border)[\\w-]*["']?\\s*[:=]\\s*["'\`{][^"'\`}]*${NOM}`,
  "i",
);

/** Les fautes d'une ligne de source (`css` : feuille de style). */
export function fautes(ligne: string, css: boolean): string[] {
  const r: string[] = [];
  if (HEX.test(ligne)) r.push("hexadécimal");
  if (FONCTION.test(ligne)) r.push("fonction de couleur");
  if (css ? NOM_CSS.test(ligne) : NOM_CODE.test(ligne)) r.push("nom de couleur");
  if (css && DUREE_CSS.test(ligne)) r.push("durée");
  if (css && PLAN_CSS.test(ligne)) r.push("z-index");
  return r;
}

/** Retire les commentaires (une couleur citée dans un commentaire est permise). */
export function sansCommentaires(source: string, css: boolean): string {
  const bloc = source.replace(/\/\*[\s\S]*?\*\//g, (m) => m.replace(/[^\n]/g, " "));
  return css ? bloc : bloc.replace(/(^|[^:"'`\\])\/\/.*$/gm, "$1");
}

const fichiers = (dossier: string): string[] =>
  readdirSync(dossier, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? fichiers(join(dossier, e.name)) : [join(dossier, e.name)],
  );

describe("aucune couleur écrite en dur hors des jetons", () => {
  const sources = fichiers("src").filter(
    (f) => /\.(tsx?|css)$/.test(f) && !/\.test\.ts$/.test(f) && f !== JETONS,
  );

  it("vérifie les feuilles de style et le code de l'interface", () => {
    expect(sources.length).toBeGreaterThan(15);
    expect(sources).toContain(join("src", "styles.css"));
    expect(sources).toContain(join("src", "components", "Canvas.tsx"));
    expect(sources).toContain(join("src", "theme", "binome.css"));
    expect(sources).toContain(join("src", "theme", "composants.css"));
    expect(sources).not.toContain(JETONS);
  });

  it("le détecteur reconnaît les couleurs en dur", () => {
    for (const [ligne, css] of [
      ["color: #fff;", true],
      ["background: #D2FF3C;", true],
      ["border: 1px solid #12345678;", true],
      ["box-shadow: 0 0 0 1px rgb(0 0 0 / .2);", true],
      ["color: rgba(0,0,0,.5);", true],
      ["color: hsl(10 50% 50%);", true],
      ["color: oklch(70% 0.1 120);", true],
      ["color: white;", true],
      ["border: 1px solid Red;", true],
      ["background: linear-gradient(black, transparent);", true],
      ["transition: opacity 200ms ease;", true],
      ["animation: x .2s;", true],
      ["z-index: 10;", true],
      [`return \`hsl(\${h} 65% 45%)\`;`, false],
      [`const c = "#3b5bdb";`, false],
      [`<path stroke="white" />`, false],
      [`style={{ background: "red" }}`, false],
      [`style={{ color: 'navy' }}`, false],
      [`const fond = "black";`, false],
      [`"border-color": "1px solid tomato"`, false],
    ] as const)
      expect(fautes(ligne, css), ligne).not.toEqual([]);
  });

  it("le détecteur laisse passer les jetons et le texte ordinaire", () => {
    for (const [ligne, css] of [
      ["color: var(--text);", true],
      ["background: var(--accent-surface); border-color: transparent;", true],
      ["color: currentColor;", true],
      ["transition: opacity var(--duration-fast) var(--ease-standard);", true],
      ["z-index: var(--z-menu);", true],
      [".chip.ready { gap: 4px; }", true],
      ["--red-thing: var(--danger);", true],
      ["font-size: var(--size-14); line-height: 1.45;", true],
      ["@media (prefers-color-scheme: dark) {", true],
      ["transform: translate(2px, 3px) scale(.98);", true],
      [`location.hash.match(/token=/); history.replaceState(null, "", "/#token")`, false],
      [`<span class="dot" style={{ background: actorColor(id) }} />`, false],
      [`const label = "Thème";`, false],
      [`// une note en orange`, false],
      [`const tan = Math.tan(x); const orange = 3;`, false],
      [`expect("le canevas").toBe(1)`, false],
      [`href="#ancre"`, false],
      [`&#160;`, false],
    ] as const)
      expect(fautes(ligne, css), ligne).toEqual([]);
  });

  it("les commentaires sont ignorés, pas le code autour", () => {
    expect(sansCommentaires("a /* #fff */ b", true)).toBe("a            b");
    expect(sansCommentaires("x // #fff\ny", false)).toBe("x \ny");
    expect(sansCommentaires(`u = "http://a"; // #fff`, false)).toBe(`u = "http://a"; `);
    expect(sansCommentaires("p { /* a\n#fff */ color: #000; }", true)).toBe("p {     \n        color: #000; }");
  });

  it.each(sources)("%s n'écrit aucune couleur, durée ni z-index en dur", (fichier) => {
    const css = fichier.endsWith(".css");
    const lignes = sansCommentaires(readFileSync(fichier, "utf8"), css).split("\n");
    const trouvees = lignes
      .map((l, i) => {
        const f = fautes(l, css);
        return f.length ? `${i + 1} (${f.join(", ")}) : ${l.trim()}` : "";
      })
      .filter(Boolean);
    expect(trouvees).toEqual([]);
  });
});
