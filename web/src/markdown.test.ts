import { describe, expect, it } from "vitest";

import { Inline, parseInline, parseMarkdown } from "./markdown";

const t = (text: string): Inline => ({ t: "text", text });

describe("blocs", () => {
  it("texte vide : aucun bloc", () => {
    expect(parseMarkdown("")).toEqual([]);
    expect(parseMarkdown("\n  \n")).toEqual([]);
  });
  it("paragraphes séparés par une ligne vide, retours à la ligne conservés", () => {
    expect(parseMarkdown("a\nb\n\nc")).toEqual([
      { t: "p", inline: [t("a\nb")] },
      { t: "p", inline: [t("c")] },
    ]);
  });
  it("listes à puces et numérotées", () => {
    expect(parseMarkdown("- un\n* **deux**\n  - trois")).toEqual([
      { t: "ul", items: [[t("un")], [{ t: "b", children: [t("deux")] }], [t("trois")]] },
    ]);
    expect(parseMarkdown("1. a\n2) b")).toEqual([{ t: "ol", items: [[t("a")], [t("b")]] }]);
  });
  it("une liste interrompt un paragraphe et inversement", () => {
    expect(parseMarkdown("avant\n- x\naprès\n1. y")).toEqual([
      { t: "p", inline: [t("avant")] },
      { t: "ul", items: [[t("x")]] },
      { t: "p", inline: [t("après")] },
      { t: "ol", items: [[t("y")]] },
    ]);
  });
  it("une liste suivie d'une liste de l'autre sorte donne deux listes", () => {
    expect(parseMarkdown("- a\n1. b")).toEqual([
      { t: "ul", items: [[t("a")]] },
      { t: "ol", items: [[t("b")]] },
    ]);
  });
  it("blocs de code avec langue, sans interprétation du contenu", () => {
    expect(parseMarkdown("```rust\nlet **x** = 1;\n\n- a\n```\nsuite")).toEqual([
      { t: "code", lang: "rust", text: "let **x** = 1;\n\n- a" },
      { t: "p", inline: [t("suite")] },
    ]);
  });
  it("bloc de code sans langue, vide ou non fermé (réponse en cours)", () => {
    expect(parseMarkdown("```\n```")).toEqual([{ t: "code", lang: "", text: "" }]);
    expect(parseMarkdown("```\na\nb")).toEqual([{ t: "code", lang: "", text: "a\nb" }]);
  });
  it("une clôture interrompt un paragraphe", () => {
    expect(parseMarkdown("a\n```\nb\n```")).toEqual([
      { t: "p", inline: [t("a")] },
      { t: "code", lang: "", text: "b" },
    ]);
  });
  it("une ouverture avec du texte après la langue n'en est pas une ; une clôture suivie de texte non plus", () => {
    expect(parseMarkdown("```a b")).toEqual([{ t: "p", inline: [t("```a b")] }]);
    expect(parseMarkdown("```\nx\n``` y")).toEqual([{ t: "code", lang: "", text: "x\n``` y" }]);
  });
  it("les fins de ligne Windows sont acceptées", () => {
    expect(parseMarkdown("a\r\n\r\n- b")).toEqual([
      { t: "p", inline: [t("a")] },
      { t: "ul", items: [[t("b")]] },
    ]);
  });
  it("le HTML brut reste du texte", () => {
    expect(parseMarkdown("<b>x</b>")).toEqual([{ t: "p", inline: [t("<b>x</b>")] }]);
  });
});

describe("détails des blocs", () => {
  it("une clôture doit commencer la ligne, et peut être suivie d'espaces", () => {
    expect(parseMarkdown("intro ```")).toEqual([{ t: "p", inline: [t("intro ```")] }]);
    expect(parseMarkdown("```js  \nx\n```  \ny")).toEqual([
      { t: "code", lang: "js", text: "x" },
      { t: "p", inline: [t("y")] },
    ]);
    expect(parseMarkdown("```\na ```\n```")).toEqual([{ t: "code", lang: "", text: "a ```" }]);
  });
  it("une puce ou un numéro doit commencer la ligne (indentation permise)", () => {
    expect(parseMarkdown("a - b")).toEqual([{ t: "p", inline: [t("a - b")] }]);
    expect(parseMarkdown("a 1. b")).toEqual([{ t: "p", inline: [t("a 1. b")] }]);
    expect(parseMarkdown("  - x\n  12. y")).toEqual([
      { t: "ul", items: [[t("x")]] },
      { t: "ol", items: [[t("y")]] },
    ]);
  });
  it("les espaces après la puce ne font pas partie de l'élément, le texte est entier", () => {
    expect(parseMarkdown("-   long texte\n10.   autre texte")).toEqual([
      { t: "ul", items: [[t("long texte")]] },
      { t: "ol", items: [[t("autre texte")]] },
    ]);
  });
  it("une ligne d'espaces sépare les paragraphes", () => {
    expect(parseMarkdown("a\n  \nb")).toEqual([
      { t: "p", inline: [t("a")] },
      { t: "p", inline: [t("b")] },
    ]);
  });
  it("un tiret sans espace n'est pas une puce", () => {
    expect(parseMarkdown("-x")).toEqual([{ t: "p", inline: [t("-x")] }]);
    expect(parseMarkdown("1.x")).toEqual([{ t: "p", inline: [t("1.x")] }]);
  });
});

describe("détails en ligne", () => {
  it("italique sur plusieurs caractères, lien http", () => {
    expect(parseInline("*abc def*")).toEqual([{ t: "i", children: [t("abc def")] }]);
    expect(parseInline("[x](http://a.b)")).toEqual([{ t: "a", href: "http://a.b", children: [t("x")] }]);
  });
});

describe("en ligne", () => {
  it("texte simple et vide", () => {
    expect(parseInline("")).toEqual([]);
    expect(parseInline("salut")).toEqual([t("salut")]);
  });
  it("gras, italique, code", () => {
    expect(parseInline("a **b** c *d* e `f`")).toEqual([
      t("a "),
      { t: "b", children: [t("b")] },
      t(" c "),
      { t: "i", children: [t("d")] },
      t(" e "),
      { t: "code", text: "f" },
    ]);
  });
  it("imbrication : italique dans le gras, le code reste brut", () => {
    expect(parseInline("**a *b* c**")).toEqual([{ t: "b", children: [t("a "), { t: "i", children: [t("b")] }, t(" c")] }]);
    expect(parseInline("`**x**`")).toEqual([{ t: "code", text: "**x**" }]);
  });
  it("marques non fermées ou vides : texte", () => {
    expect(parseInline("**a")).toEqual([t("**a")]);
    expect(parseInline("*a")).toEqual([t("*a")]);
    expect(parseInline("`a")).toEqual([t("`a")]);
    expect(parseInline("** a**")).toEqual([t("** a**")]);
    expect(parseInline("* a*")).toEqual([t("* a*")]);
    expect(parseInline("2 * 3 * 4")).toEqual([t("2 * 3 * 4")]);
    expect(parseInline("``")).toEqual([t("``")]);
  });
  it("le code ne traverse pas les lignes", () => {
    expect(parseInline("`a\nb`")).toEqual([t("`a\nb`")]);
  });
  it("liens markdown et adresses nues http(s)", () => {
    expect(parseInline("[doc](https://ex.org/a?b=1) puis http://x.fr/p.")).toEqual([
      { t: "a", href: "https://ex.org/a?b=1", children: [t("doc")] },
      t(" puis "),
      { t: "a", href: "http://x.fr/p", children: [t("http://x.fr/p")] },
      t("."),
    ]);
  });
  it("adresse entre parenthèses : la parenthèse n'en fait pas partie", () => {
    expect(parseInline("(voir https://a.b/c)")).toEqual([
      t("(voir "),
      { t: "a", href: "https://a.b/c", children: [t("https://a.b/c")] },
      t(")"),
    ]);
  });
  it("refuse les liens dangereux", () => {
    expect(parseInline("[x](javascript:alert(1))")).toEqual([t("[x](javascript:alert(1))")]);
    expect(parseInline("ftp://a.b")).toEqual([t("ftp://a.b")]);
    expect(parseInline("http://")).toEqual([t("http://")]);
  });
});
