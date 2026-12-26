import { describe, expect, it } from "vitest";

import { type BlocDoc, lireDocument, texteDe } from "./documentMd";
import { parseInline } from "./markdown";

const t = (text: string) => ({ t: "text", text });
const p = (text: string) => ({ t: "p", inline: [t(text)] });
/** Sans les numéros de ligne, vérifiés à part. */
const lire = (src: string) => lireDocument(src).map(({ ligne: _, ...b }) => b);
const ligne = (src: string) => (lire(src)[0] as Extract<BlocDoc, { t: "p" }>).inline;

describe("les blocs d'un document", () => {
  it("titres, avec leur ancre", () => {
    expect(lire("# Un titre\n\n### L'été, déjà ##\n####### non\n#non")).toEqual([
      { t: "h", niveau: 1, inline: [t("Un titre")], ancre: "un-titre" },
      { t: "h", niveau: 3, inline: [t("L'été, déjà")], ancre: "lété-déjà" },
      p("####### non\n#non"),
    ]);
    expect(lire("# a\n# a\n# a").map((b) => (b as { ancre: string }).ancre)).toEqual(["a", "a-1", "a-2"]);
    expect(lire("Titre\n===\nAutre\n---")).toEqual([
      { t: "h", niveau: 1, inline: [t("Titre")], ancre: "titre" },
      { t: "h", niveau: 2, inline: [t("Autre")], ancre: "autre" },
    ]);
  });

  it("paragraphes, et retours forcés", () => {
    expect(lire("a\nb\n\n\nc")).toEqual([p("a\nb"), p("c")]);
    expect(ligne("a  \nb\\\nc")).toEqual([t("a"), { t: "br" }, t("b"), { t: "br" }, t("c")]);
    expect(lire("")).toEqual([]);
  });

  it("code, entre clôtures ou en retrait", () => {
    expect(lire("```rust title=x\n# a\n\n```\n~~~\n```\n~~~")).toEqual([
      { t: "code", lang: "rust", text: "# a\n" },
      { t: "code", lang: "", text: "```" },
    ]);
    expect(lire("````\n```\n````")).toEqual([{ t: "code", lang: "", text: "```" }]);
    expect(lire("    a\n\n      b\n\nc")).toEqual([{ t: "code", lang: "", text: "a\n\n  b" }, p("c")]);
    expect(lire("```\nouvert")).toEqual([{ t: "code", lang: "", text: "ouvert" }]);
  });

  it("listes, emboîtées, à cocher, numérotées", () => {
    expect(lire("- a\n  - b\n  - c\n- d")).toEqual([
      {
        t: "liste",
        debut: null,
        elements: [
          { coche: null, blocs: [p("a"), { t: "liste", debut: null, elements: [{ coche: null, blocs: [p("b")] }, { coche: null, blocs: [p("c")] }] }] },
          { coche: null, blocs: [p("d")] },
        ],
      },
    ]);
    expect(lire("3. a\n4. b")).toMatchObject([{ t: "liste", debut: 3, elements: [{ blocs: [p("a")] }, { blocs: [p("b")] }] }]);
    expect(lire("- [ ] a\n- [x] b\n- [X] c\n- [y] d")).toMatchObject([
      { elements: [{ coche: false, blocs: [p("a")] }, { coche: true }, { coche: true }, { coche: null, blocs: [p("[y] d")] }] },
    ]);
    // Une autre sorte de puce, un autre genre : une autre liste.
    expect(lire("- a\n1. b").map((b) => b.t)).toEqual(["liste", "liste"]);
  });

  it("un élément de liste garde ses paragraphes et son code", () => {
    expect(lire("1. a\n\n   suite\n\n   ```\n   x\n   ```\n2. b\n\naprès")).toEqual([
      {
        t: "liste",
        debut: 1,
        elements: [
          { coche: null, blocs: [p("a"), p("suite"), { t: "code", lang: "", text: "x" }] },
          { coche: null, blocs: [p("b")] },
        ],
      },
      p("après"),
    ]);
    // Une ligne qui continue sans retrait appartient encore au paragraphe.
    expect(lire("- a\nb")).toMatchObject([{ elements: [{ blocs: [p("a\nb")] }] }]);
    expect(lire("- a\n# b").map((b) => b.t)).toEqual(["liste", "h"]);
  });

  it("citations, qui contiennent d'autres blocs", () => {
    expect(lire("> a\n> - b\n\nc")).toEqual([
      { t: "citation", blocs: [p("a"), { t: "liste", debut: null, elements: [{ coche: null, blocs: [p("b")] }] }] },
      p("c"),
    ]);
  });

  it("traits", () => {
    expect(lire("***\n\n- - -\n\n___\n\n--")).toEqual([{ t: "trait" }, { t: "trait" }, { t: "trait" }, p("--")]);
  });

  it("tables, avec leur alignement", () => {
    expect(lire("| A | B |\n|:--|--:|\n| 1 | `a\\|b` |\n| 2 |\nfin\n\nsuite")).toEqual([
      {
        t: "table",
        aligne: ["left", "right"],
        entete: [[t("A")], [t("B")]],
        lignes: [
          [[t("1")], [{ t: "code", text: "a|b" }]],
          [[t("2")], []],
          [[t("fin")], []],
        ],
      },
      p("suite"),
    ]);
    expect(lire("A | B\n--- | :-:\n1 | 2 | 3")).toMatchObject([{ aligne: [null, "center"], lignes: [[[t("1")], [t("2")]]] }]);
    // Pas le même nombre de colonnes : ce n'est pas une table.
    expect(lire("a | b\n---")[0].t).toBe("h");
    expect(lire("a | b\n--- | --- | ---")[0].t).toBe("p");
  });

  it("l'en-tête YAML d'un document se lit comme du code, un commentaire ne se montre pas", () => {
    expect(lire("---\ntitre: a\n---\nb")).toEqual([{ t: "code", lang: "yaml", text: "titre: a" }, p("b")]);
    expect(lire("---\n\na")).toEqual([{ t: "trait" }, p("a")]);
    expect(lire("a\n\n<!-- caché\n\nencore -->\nb")).toEqual([p("a"), p("b")]);
  });

  it("les fins de ligne Windows ne changent rien", () => {
    expect(lire("# a\r\n\r\nb\r\n")).toEqual(lire("# a\n\nb\n"));
  });

  it("chaque bloc sait à quelle ligne il commence", () => {
    expect(lireDocument("# a\n\nb\nc\n\n- d\n\n```\nx\n```\nfin").map((b) => b.ligne)).toEqual([1, 3, 6, 8, 11]);
    expect(lireDocument("---\na: 1\n---\n# b").map((b) => b.ligne)).toEqual([1, 4]);
  });
});

describe("dans une ligne", () => {
  it("images et liens de toute sorte, sans rien interpréter", () => {
    expect(ligne("![un **plan**](img/a.png \"Titre\")")).toEqual([{ t: "img", src: "img/a.png", alt: "un **plan**" }]);
    expect(ligne("[**ici**](../b.md#x)")).toEqual([{ t: "a", href: "../b.md#x", children: [{ t: "b", children: [t("ici")] }] }]);
    expect(ligne("[a](<b c.md>)")).toEqual([{ t: "a", href: "b c.md", children: [t("a")] }]);
    expect(ligne("[a](b(1).md)")).toEqual([{ t: "a", href: "b(1).md", children: [t("a")] }]);
    expect(ligne("<https://a.fr>")).toEqual([{ t: "a", href: "https://a.fr", children: [t("https://a.fr")] }]);
    expect(ligne("[![logo](a.svg)](b.md)")).toEqual([{ t: "a", href: "b.md", children: [{ t: "img", src: "a.svg", alt: "logo" }] }]);
    expect(ligne("<img src=x onerror=alert(1)>")).toEqual([t("<img src=x onerror=alert(1)>")]);
    expect(ligne("[a]")).toEqual([t("[a]")]);
  });
  it("gras, italique, barré, code et caractères protégés", () => {
    expect(ligne("__a__ _b_ ~~c~~ **d** *e*")).toEqual([
      { t: "b", children: [t("a")] },
      t(" "),
      { t: "i", children: [t("b")] },
      t(" "),
      { t: "s", children: [t("c")] },
      t(" "),
      { t: "b", children: [t("d")] },
      t(" "),
      { t: "i", children: [t("e")] },
    ]);
    // Un souligné dans un mot n'est pas de l'italique.
    expect(ligne("un_nom_long et __init__py")).toEqual([t("un_nom_long et __init__py")]);
    expect(ligne("\\*a\\* \\_b\\_ \\x")).toEqual([t("*a* _b_ \\x")]);
    expect(ligne("``a ` b``")).toEqual([{ t: "code", text: "a ` b" }]);
    expect(ligne("a &amp; b &lt;c&gt; &nbsp;d &copie;")).toEqual([t("a & b <c> \u00a0d &copie;")]);
  });
  it("la conversation, elle, garde ses seules règles", () => {
    expect(parseInline("![a](b.png) &amp;")).toEqual([t("!"), { t: "fichier", chemin: "b.png", children: [t("a")] }, t(" &amp;")]);
  });
  it("le texte nu d'un titre", () => {
    expect(texteDe(ligne("a **b `c`** ![d](e) [f](g)  \nh"))).toBe("a b c d f h");
  });
});

describe("les cas limites de l'écriture", () => {
  const code = (text: string, lang = "") => ({ t: "code", lang, text });
  const genres = (src: string) => lire(src).map((b) => b.t);

  it.each<[string, string]>([
    ["` a `", "a"],
    ["` ab `", "ab"],
    ["`a b `", "a b "],
    ["` a b`", " a b"],
    ["`  `", "  "],
  ])("code dans une ligne : %j", (src, text) => {
    expect(ligne(src)).toEqual([{ t: "code", text }]);
  });

  it("un souligné ne marque qu'au bord d'un mot", () => {
    expect(ligne("a_b_ c__d__ e")).toEqual([t("a_b_ c__d__ e")]);
    expect(ligne("__a_ b")).toEqual([t("__a_ b")]);
    expect(ligne("__a b__ _c d_ ~~e f~~")).toEqual([
      { t: "b", children: [t("a b")] },
      t(" "),
      { t: "i", children: [t("c d")] },
      t(" "),
      { t: "s", children: [t("e f")] },
    ]);
  });

  it("adresses et entités", () => {
    expect(ligne("<http://a.fr>")).toEqual([{ t: "a", href: "http://a.fr", children: [t("http://a.fr")] }]);
    expect(ligne("&quot;a&quot;")).toEqual([t('"a"')]);
  });

  it("titres vides, espacés, soulignés de travers", () => {
    expect(lire("#")).toEqual([{ t: "h", niveau: 1, inline: [], ancre: "" }]);
    expect(lire("#   a !  ##  ")).toEqual([{ t: "h", niveau: 1, inline: [t("a !")], ancre: "a" }]);
    expect(genres("a\n===  ")).toEqual(["h"]);
  });

  it("une ligne blanche sépare, un retrait ne compte pas", () => {
    expect(lire("a\n  \n   b\n   c  ")).toEqual([p("a"), p("b\nc")]);
  });

  it("commentaires en retrait, ou jamais fermés", () => {
    expect(lire("  <!-- x -->\nb")).toEqual([p("b")]);
    expect(lire("a\n\n<!-- ouvert\nb")).toEqual([p("a")]);
  });

  it("une clôture en retrait retire le sien, et rien de plus", () => {
    expect(lire("  ```\n  x\n    y\n  ```")).toEqual([code("x\n  y")]);
    expect(genres("a ```\nb")).toEqual(["p"]);
    expect(genres("```a`b\nc")).toEqual(["p"]);
  });

  it("du code en retrait jusqu'au bout ; des espaces au milieu n'en sont pas", () => {
    expect(lire("    a\n    b")).toEqual([code("a\nb")]);
    expect(lire("a    b")).toEqual([p("a    b")]);
  });

  it("traits", () => {
    expect(genres("---  ")).toEqual(["trait"]);
    expect(genres("a ***")).toEqual(["p"]);
    expect(genres("--- a")).toEqual(["p"]);
  });

  it("une citation prend la suite de son paragraphe, pas un autre bloc", () => {
    expect(lire(">a\nb")).toEqual([{ t: "citation", blocs: [p("a\nb")] }]);
    expect(genres("> a\n- b")).toEqual(["citation", "liste"]);
  });

  it("listes : numéros à deux chiffres, genres, lignes vides à la fin", () => {
    expect(lire("10. a\n11. b\n\n")).toMatchObject([{ t: "liste", debut: 10, elements: [{}, {}] }]);
    expect(genres("1. a\n2) b")).toEqual(["liste", "liste"]);
  });

  it("listes : le retrait de la suite est celui du texte", () => {
    const element = (src: string) => (lire(src)[0] as Extract<BlocDoc, { t: "liste" }>).elements[0];
    expect(element("-    a").blocs).toEqual([p("a")]);
    expect(element("-      a").blocs).toEqual([code(" a")]);
    expect(element("-\n      a").blocs).toEqual([code("a")]);
    expect(genres("-   a\n\n  b")).toEqual(["liste", "p"]);
    expect(element("- a\n\n\tb").blocs).toEqual([p("a"), p("b")]);
    expect(element("- a\n\n\t\tx").blocs).toEqual([p("a"), code("  x")]);
    expect(element("- a [x] b")).toEqual({ coche: null, blocs: [p("a [x] b")] });
    expect(element("- [x]      a")).toEqual({ coche: true, blocs: [p("a")] });
  });

  it("tables : les façons d'écrire la ligne de tirets", () => {
    for (const src of ["  | a | b |\n|  --|--|", "a|b\n--|--", "a|b|c\n -- | -- | --", "a|b\n|--|--|  "]) expect(genres(src), src).toEqual(["table"]);
    for (const src of ["a | b\nc --|--", "a | b\n--|-- c", "a | b"]) expect(genres(src), src).toEqual(["p"]);
    expect(genres("a|b\n--|--\n1|2\n# c")).toEqual(["table", "h"]);
  });

  it("la marque d'ordre des octets s'en va, en tête seulement ; l'en-tête garde ses lignes", () => {
    expect(genres("\ufeff# a")).toEqual(["h"]);
    expect(lire("a\ufeffb")).toEqual([p("a\ufeffb")]);
    expect(lire("---\na: 1\nb: 2\n---")).toEqual([code("a: 1\nb: 2", "yaml")]);
  });
});
