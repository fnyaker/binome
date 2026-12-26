import { describe, expect, it } from "vitest";

import { type Block, type Inline, insecables, lienFichier, parseInline, parseMarkdown } from "./markdown";

const t = (text: string): Inline => ({ t: "text", text });
const p = (...inline: Inline[]): Block => ({ t: "p", inline });
/** Un élément de liste d'une ligne. */
const li = (...inline: Inline[]) => ({ blocs: [p(...inline)] });
const ul = (...items: { blocs: Block[]; coche?: boolean }[]): Block => ({ t: "ul", items });
const ol = (debut: number, ...items: { blocs: Block[] }[]): Block => ({ t: "ol", debut, items });

describe("blocs", () => {
  it("texte vide : aucun bloc", () => {
    expect(parseMarkdown("")).toEqual([]);
    expect(parseMarkdown("\n  \n")).toEqual([]);
  });
  it("paragraphes séparés par une ligne vide ou d'espaces, retours à la ligne conservés", () => {
    expect(parseMarkdown("a\nb\n\nc")).toEqual([p(t("a\nb")), p(t("c"))]);
    expect(parseMarkdown("a\n  \nb")).toEqual([p(t("a")), p(t("b"))]);
  });
  it("les fins de ligne Windows sont acceptées", () => {
    expect(parseMarkdown("a\r\n\r\n- b")).toEqual([p(t("a")), ul(li(t("b")))]);
  });
  it("le HTML brut reste du texte", () => {
    expect(parseMarkdown("<b>x</b>")).toEqual([p(t("<b>x</b>"))]);
  });
});

describe("titres", () => {
  it("de un à six dièses, avec leur mise en forme", () => {
    expect(parseMarkdown("# Un")).toEqual([{ t: "h", niveau: 1, inline: [t("Un")] }]);
    expect(parseMarkdown("###   Trois **fort**  ")).toEqual([
      { t: "h", niveau: 3, inline: [t("Trois "), { t: "b", children: [t("fort")] }] },
    ]);
    expect(parseMarkdown("   ###### Six")).toEqual([{ t: "h", niveau: 6, inline: [t("Six")] }]);
  });
  it("les dièses de fermeture partent, celui d'un mot reste", () => {
    expect(parseMarkdown("## Fin ##")).toEqual([{ t: "h", niveau: 2, inline: [t("Fin")] }]);
    expect(parseMarkdown("## Fin   ##")).toEqual([{ t: "h", niveau: 2, inline: [t("Fin")] }]);
    expect(parseMarkdown("## En C#")).toEqual([{ t: "h", niveau: 2, inline: [t("En C#")] }]);
  });
  it("un titre interrompt un paragraphe et n'avale pas la suite", () => {
    expect(parseMarkdown("avant\n## T\naprès")).toEqual([
      p(t("avant")),
      { t: "h", niveau: 2, inline: [t("T")] },
      p(t("après")),
    ]);
  });
  it("sept dièses, un dièse collé, seul, au milieu ou trop en retrait : du texte", () => {
    for (const s of ["####### x", "#étiquette", "#", "a # b", "    # x"]) expect(parseMarkdown(s)).toEqual([p(t(s))]);
  });
});

describe("filets", () => {
  it("trois tirets, étoiles ou soulignés, espacés ou non", () => {
    for (const s of ["---", "***", "___", "- - -", "  -----  "]) expect(parseMarkdown(s)).toEqual([{ t: "hr" }]);
  });
  it("un filet interrompt un paragraphe et une liste", () => {
    expect(parseMarkdown("a\n---\nb")).toEqual([p(t("a")), { t: "hr" }, p(t("b"))]);
    expect(parseMarkdown("- a\n- - -\n- b")).toEqual([ul(li(t("a"))), { t: "hr" }, ul(li(t("b")))]);
  });
  it("deux tirets, ou des signes mêlés : du texte", () => {
    for (const s of ["--", "-*-", "---x", "x---"]) expect(parseMarkdown(s)).toEqual([p(t(s))]);
  });
});

describe("citations", () => {
  it("leurs lignes se suivent et contiennent des blocs", () => {
    expect(parseMarkdown("avant\n> a\n>b\n>\n> - c\naprès")).toEqual([
      p(t("avant")),
      { t: "quote", blocs: [p(t("a\nb")), ul(li(t("c")))] },
      p(t("après")),
    ]);
  });
  it("une seule espace part : le retrait du code reste", () => {
    expect(parseMarkdown("> ```\n>   x\n> ```")).toEqual([{ t: "quote", blocs: [{ t: "code", lang: "", text: "  x" }] }]);
  });
  it("un chevron au milieu d'une ligne n'en est pas une", () => {
    expect(parseMarkdown("a > b")).toEqual([p(t("a > b"))]);
  });
});

describe("listes", () => {
  it("à puces et numérotées", () => {
    expect(parseMarkdown("- un\n* **deux**\n+ trois")).toEqual([
      ul(li(t("un")), li({ t: "b", children: [t("deux")] }), li(t("trois"))),
    ]);
    expect(parseMarkdown("1. a\n2) b")).toEqual([ol(1, li(t("a")), li(t("b")))]);
  });
  it("une liste interrompt un paragraphe et inversement", () => {
    expect(parseMarkdown("avant\n- x\naprès\n1. y")).toEqual([p(t("avant")), ul(li(t("x"))), p(t("après")), ol(1, li(t("y")))]);
  });
  it("une liste suivie d'une liste de l'autre sorte donne deux listes", () => {
    expect(parseMarkdown("- a\n1. b")).toEqual([ul(li(t("a"))), ol(1, li(t("b")))]);
    expect(parseMarkdown("  - x\n  12. y")).toEqual([ul(li(t("x"))), ol(12, li(t("y")))]);
  });
  it("les espaces après la puce ne font pas partie de l'élément, le texte est entier", () => {
    expect(parseMarkdown("-   long texte\n10.   autre texte")).toEqual([ul(li(t("long texte"))), ol(10, li(t("autre texte")))]);
  });
  it("un tiret ou un numéro sans espace, ou au milieu d'une ligne, n'est pas une puce", () => {
    for (const s of ["-x", "1.x", "a - b", "a 1. b"]) expect(parseMarkdown(s)).toEqual([p(t(s))]);
  });
  it("une ligne vide entre deux éléments ne refait pas une liste : les numéros se suivent", () => {
    expect(parseMarkdown("1. a\n\n2. b\n\n\n3. c")).toEqual([ol(1, li(t("a")), li(t("b")), li(t("c")))]);
  });
  it("une ligne vide puis un texte sans retrait finit la liste", () => {
    expect(parseMarkdown("- a\n\nfin")).toEqual([ul(li(t("a"))), p(t("fin"))]);
    expect(parseMarkdown("- a\n\n")).toEqual([ul(li(t("a")))]);
    expect(parseMarkdown("- a\n\n1. b")).toEqual([ul(li(t("a"))), ol(1, li(t("b")))]);
  });
  it("les sous-listes gardent leur place, sur plusieurs niveaux", () => {
    expect(parseMarkdown("- a\n  - b\n    1. c\n  - d\n- e")).toEqual([
      ul({ blocs: [p(t("a")), ul({ blocs: [p(t("b")), ol(1, li(t("c")))] }, li(t("d")))] }, li(t("e"))),
    ]);
    // Deux espaces suffisent sous un numéro, comme les agents l'écrivent souvent.
    expect(parseMarkdown("1. a\n  - b\n2. c")).toEqual([ol(1, { blocs: [p(t("a")), ul(li(t("b")))] }, li(t("c")))]);
  });
  it("une espace de trop ne fait pas une sous-liste", () => {
    expect(parseMarkdown("- a\n - b")).toEqual([ul(li(t("a")), li(t("b")))]);
  });
  it("un élément contient sa suite, ses paragraphes et son code", () => {
    expect(parseMarkdown("1. a\n   suite\n\n   autre\n   ```sh\n     ls\n   ```\n2. b")).toEqual([
      ol(1, { blocs: [p(t("a\nsuite")), p(t("autre")), { t: "code", lang: "sh", text: "  ls" }] }, li(t("b"))),
    ]);
  });
  it("les cases à cocher, vides ou pleines", () => {
    expect(parseMarkdown("- [ ] à faire\n- [x]  fait\n- [X] aussi\n- [y] non\n- [x]collé\n- voir [x] là")).toEqual([
      ul(
        { coche: false, blocs: [p(t("à faire"))] },
        { coche: true, blocs: [p(t("fait"))] },
        { coche: true, blocs: [p(t("aussi"))] },
        li(t("[y] non")),
        li(t("[x]collé")),
        li(t("voir [x] là")),
      ),
    ]);
  });
});

describe("blocs de code", () => {
  it("avec langue, sans interprétation du contenu", () => {
    expect(parseMarkdown("```rust\nlet **x** = 1;\n\n- a\n```\nsuite")).toEqual([
      { t: "code", lang: "rust", text: "let **x** = 1;\n\n- a" },
      p(t("suite")),
    ]);
  });
  it("sans langue, vide ou non fermé (réponse en cours)", () => {
    expect(parseMarkdown("```\n```")).toEqual([{ t: "code", lang: "", text: "" }]);
    expect(parseMarkdown("```\na\nb")).toEqual([{ t: "code", lang: "", text: "a\nb" }]);
  });
  it("une clôture interrompt un paragraphe", () => {
    expect(parseMarkdown("a\n```\nb\n```")).toEqual([p(t("a")), { t: "code", lang: "", text: "b" }]);
  });
  it("une ouverture avec du texte après la langue n'en est pas une ; une clôture suivie de texte non plus", () => {
    expect(parseMarkdown("```a b")).toEqual([p(t("```a b"))]);
    expect(parseMarkdown("```\nx\n``` y")).toEqual([{ t: "code", lang: "", text: "x\n``` y" }]);
  });
  it("une clôture commence la ligne, et peut être suivie d'espaces", () => {
    expect(parseMarkdown("intro ```")).toEqual([p(t("intro ```"))]);
    expect(parseMarkdown("```js  \nx\n```  \ny")).toEqual([{ t: "code", lang: "js", text: "x" }, p(t("y"))]);
    expect(parseMarkdown("```\n ``  \n```")).toEqual([{ t: "code", lang: "", text: " ``  " }]);
    expect(parseMarkdown("```\na ```\n```")).toEqual([{ t: "code", lang: "", text: "a ```" }]);
  });
  it("une clôture plus longue en contient une plus courte ; les tildes marchent aussi", () => {
    expect(parseMarkdown("````md\n```\nx\n```\n````\ny")).toEqual([{ t: "code", lang: "md", text: "```\nx\n```" }, p(t("y"))]);
    expect(parseMarkdown("~~~\n```\n~~~~\ny")).toEqual([{ t: "code", lang: "", text: "```" }, p(t("y"))]);
  });
});

describe("tableaux", () => {
  const cellule = (s: string) => [t(s)];
  it("en-tête, alignements et lignes", () => {
    expect(parseMarkdown("| A | B | C | D |\n| --- | :-- | :-: | --: |\n| 1 | **2** | 3 | 4 |\nfin")).toEqual([
      {
        t: "table",
        alignements: [undefined, "left", "center", "right"],
        entete: ["A", "B", "C", "D"].map(cellule),
        lignes: [[cellule("1"), [{ t: "b", children: [t("2")] }], cellule("3"), cellule("4")]],
      },
      p(t("fin")),
    ]);
  });
  it("sans barres au bord, sans ligne (réponse en cours)", () => {
    expect(parseMarkdown("A | B\n--|--")).toEqual([
      { t: "table", alignements: [undefined, undefined], entete: [cellule("A"), cellule("B")], lignes: [] },
    ]);
  });
  it("une seule colonne, avec ses barres", () => {
    expect(parseMarkdown(" | A | \n |---| \n | 1 | ")).toEqual([
      { t: "table", alignements: [undefined], entete: [cellule("A")], lignes: [[cellule("1")]] },
    ]);
  });
  it("une ligne trop courte se complète, trop longue se coupe ; une barre échappée reste", () => {
    expect(parseMarkdown("| A | B |\n|---|---|\n| 1 |\n| a \\| b | 2 | 3 |")).toEqual([
      {
        t: "table",
        alignements: [undefined, undefined],
        entete: [cellule("A"), cellule("B")],
        lignes: [
          [cellule("1"), []],
          [cellule("a | b"), cellule("2")],
        ],
      },
    ]);
  });
  it("interrompt un paragraphe et s'arrête à une ligne vide", () => {
    const b = parseMarkdown("avant\n| A | B |\n|---|---|\n| 1 | 2 |\n\n| pas | tableau |");
    expect(b.map((x) => x.t)).toEqual(["p", "table", "p"]);
    expect(b[0]).toEqual(p(t("avant")));
  });
  it("sans séparateur, ou avec un autre nombre de colonnes : du texte", () => {
    for (const s of ["| a | b |", "| a | b |\n| c | d |", "| a | b |\n|---|", "a\n--|--", "| a | b |\nx |---|---|", "| a | b |\n|---|---| x", "| a | b |\n|x---|---|", "| a | b |\n|---|---x|"])
      expect(parseMarkdown(s)).toEqual([p(t(s))]);
    // Un filet n'est pas un séparateur d'une colonne.
    expect(parseMarkdown("a\n---")).toEqual([p(t("a")), { t: "hr" }]);
  });
});

describe("en ligne", () => {
  it("texte simple et vide", () => {
    expect(parseInline("")).toEqual([]);
    expect(parseInline("salut")).toEqual([t("salut")]);
  });
  it("gras, italique, barré, code", () => {
    expect(parseInline("a **b** c *def g* e `f` ~~hi~~")).toEqual([
      t("a "),
      { t: "b", children: [t("b")] },
      t(" c "),
      { t: "i", children: [t("def g")] },
      t(" e "),
      { t: "code", text: "f" },
      t(" "),
      { t: "s", children: [t("hi")] },
    ]);
  });
  it("les soulignés mettent en forme un mot entier, jamais un nom de variable", () => {
    expect(parseInline("_un mot_ et __deux__")).toEqual([
      { t: "i", children: [t("un mot")] },
      t(" et "),
      { t: "b", children: [t("deux")] },
    ]);
    for (const s of ["mon_nom_long", "a__b__c", "_ a_", "__ a__", "é_a_", "_a_é", "__a__é", "1_a_", "_a_1", "1__a__", "__a__1"]) expect(parseInline(s)).toEqual([t(s)]);
  });
  it("imbrication : italique dans le gras, le code reste brut", () => {
    expect(parseInline("**a *b* c**")).toEqual([{ t: "b", children: [t("a "), { t: "i", children: [t("b")] }, t(" c")] }]);
    expect(parseInline("`**x**`")).toEqual([{ t: "code", text: "**x**" }]);
  });
  it("marques non fermées ou vides : texte", () => {
    for (const s of ["**a", "*a", "`a", "** a**", "* a*", "2 * 3 * 4", "``", "~~a", "~~ a~~", "~a~", "`a\nb`"])
      expect(parseInline(s)).toEqual([t(s)]);
  });
  it("liens markdown et adresses nues http(s)", () => {
    expect(parseInline("[doc](https://ex.org/a?b=1) puis http://x.fr/p.")).toEqual([
      { t: "a", href: "https://ex.org/a?b=1", children: [t("doc")] },
      t(" puis "),
      { t: "a", href: "http://x.fr/p", children: [t("http://x.fr/p")] },
      t("."),
    ]);
    expect(parseInline("[x](http://a.b)")).toEqual([{ t: "a", href: "http://a.b", children: [t("x")] }]);
  });
  it("adresse entre parenthèses : la parenthèse n'en fait pas partie", () => {
    expect(parseInline("(voir https://a.b/c)")).toEqual([
      t("(voir "),
      { t: "a", href: "https://a.b/c", children: [t("https://a.b/c")] },
      t(")"),
    ]);
  });
  it("refuse les liens dangereux", () => {
    for (const s of ["[x](javascript:alert(1))", "[x](data:text/html,a.b)", "ftp://a.b", "http://"]) expect(parseInline(s)).toEqual([t(s)]);
  });
  it("une adresse cachée derrière un autre protocole n'ouvre que l'adresse", () => {
    expect(parseInline("[x](javascript:https://a.b)")).toEqual([
      t("[x](javascript:"),
      { t: "a", href: "https://a.b", children: [t("https://a.b")] },
      t(")"),
    ]);
  });
  it("un lien vers un fichier du projet s'ouvre dans la carte Code", () => {
    expect(parseInline("voir [le `main`](src/main.rs:12)")).toEqual([
      t("voir "),
      { t: "fichier", chemin: "src/main.rs", lignes: { de: 12, a: 12 }, children: [t("le "), { t: "code", text: "main" }] },
    ]);
    expect(parseInline("[x](/etc/passwd)")).toEqual([t("[x](/etc/passwd)")]);
  });
});

describe("espaces insécables", () => {
  it("un guillemet ou une ponctuation double ne se retrouve pas seul au bord d'une ligne", () => {
    expect(insecables("la carte « Code » : prête ! Ou ; non ?")).toBe("la carte «\u00a0Code\u00a0»\u00a0: prête\u00a0! Ou\u00a0; non\u00a0?");
  });
  it("le reste ne change pas, et la longueur non plus (les mentions s'y repèrent)", () => {
    for (const s of ["a b", "a:b", "« » :: x"]) expect(insecables(s)).toHaveLength(s.length);
    expect(insecables("a :b, let x = y ? 1 : 2")).toBe("a :b, let x = y\u00a0? 1\u00a0: 2");
  });
});

describe("lien vers un fichier", () => {
  it("un chemin du projet, avec ou sans lignes", () => {
    expect(lienFichier("docs/plan.md")).toEqual({ chemin: "docs/plan.md" });
    expect(lienFichier("./plan.md")).toEqual({ chemin: "plan.md" });
    expect(lienFichier("plan.md:3:14")).toEqual({ chemin: "plan.md", lignes: { de: 3, a: 3 } });
    expect(lienFichier("plan.md#L10-L25")).toEqual({ chemin: "plan.md", lignes: { de: 10, a: 25 } });
    expect(lienFichier("plan.md:10-25")).toEqual({ chemin: "plan.md", lignes: { de: 10, a: 25 } });
  });
  it("le dossier du projet vu du conteneur, et les dossiers partagés", () => {
    expect(lienFichier("/projet/src/a.rs")).toEqual({ chemin: "src/a.rs" });
    expect(lienFichier("src/projet/a.rs")).toEqual({ chemin: "src/projet/a.rs" });
    expect(lienFichier("/dossiers/notes/a.md")).toEqual({ chemin: "/dossiers/notes/a.md" });
  });
  it("ni une adresse, ni une ancre, ni un mot, ni un fichier hors du projet", () => {
    for (const s of ["mailto:a@b.fr", "javascript:alert(1)", "#partie", "mot", "../a.md", "/etc/passwd", "a.md:x", "a.md:3x", "xa.md:3 "])
      expect(lienFichier(s)).toBeNull();
  });
});
