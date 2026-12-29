import { describe, expect, it } from "vitest";

import { cles, defaut, fautesAPart, remplacer, reperer } from "../../outils/textes";

const vus = (source: string, fichier = "a.tsx") => reperer(source, fichier).map((r) => [r.texte, r.automatique]);
const neuf = (source: string, fichier = "a.tsx") => remplacer(source, fichier, "./langues/langue").replace(/^import .*\n/, "");

describe("repérer les textes en dur", () => {
  it("voit le texte entre deux balises et dans les propriétés montrées", () => {
    expect(vus(`const a = <p title="supprimer">Aucune copie</p>;`)).toEqual([["supprimer", true], ["Aucune copie", true]]);
    expect(vus(`const a = <Ligne nom="Thème" class="petit discret" id="Truc" data-reglage="Machin" d="M 1 2" />;`)).toEqual([["Thème", true]]);
  });

  it("voit les textes du code, pas les mots de la machine", () => {
    expect(vus(`const a = "Rien à lire"; const b = "encre"; const c = "fil-de-fer"; const d = "Mémoire";`, "a.ts")).toEqual([["Rien à lire", true], ["Mémoire", true]]);
    expect(vus(`import x from "Un module"; if (e.key === "Escape" || e.key === "Enter") f(); type T = "Un type"; o["Une clé"];`, "a.ts")).toEqual([]);
    expect(vus(`document.querySelector("p .Un a"); e.setAttribute("Titre", "Le titre"); console.warn("Pas montré ici");`, "a.ts")).toEqual([["Le titre", true]]);
    expect(vus(`const a = { nom: "agent", id: "agent", libelle: "tous", "Clé dite": 1 };`, "a.ts")).toEqual([["agent", true], ["tous", true]]);
    expect(vus(`f("https://exemple.org/Un"); f("application/json"); f("M 0 0 L 1 1"); f("fr-FR"); f("+ 12 %"); f("var(--encre) solid 1px");`, "a.ts")).toEqual([]);
  });

  it("compte un texte comparé comme à reprendre à la main", () => {
    expect(vus(`if (nom === "Mémoire") f();`, "a.ts")).toEqual([["Mémoire", false]]);
  });

  it("ne voit plus ce qui est traduit", () => {
    expect(vus(`const a = <p>{tr("Aucune copie")}</p>; trn(n, "{n} été", "{n} étés"); tr("Il a {n}", { n: "Été" });`)).toEqual([["Été", true]]);
  });

  it("laisse une ligne marquée, avec sa raison", () => {
    expect(vus(`// pas-un-texte : nom de police\nconst a = "Instrument Sans";\nconst b = "Instrument Sans";`, "a.ts")).toEqual([["Instrument Sans", true]]);
  });
});

describe("remplacer les textes en dur", () => {
  it("met chaque texte dans tr, avec l'import", () => {
    expect(remplacer(`import { a } from "./a";\n\nconst b = "Rien à lire";\n`, "a.ts", "./langues/langue")).toBe(
      `import { a } from "./a";\nimport { tr } from "./langues/langue";\n\nconst b = tr("Rien à lire");\n`,
    );
    expect(remplacer(`import { tr } from "./langues/langue";\nconst b = "Rien à lire";\n`, "a.ts", "./langues/langue")).toBe(
      `import { tr } from "./langues/langue";\nconst b = tr("Rien à lire");\n`,
    );
    expect(remplacer(`const b = 1;\n`, "a.ts", "./langues/langue")).toBe(`const b = 1;\n`);
    expect(neuf(`const a = <p title="Fermer">Aucune copie</p>;`)).toBe(`const a = <p title={tr("Fermer")}>{tr("Aucune copie")}</p>;`);
  });

  it("nomme les valeurs d'un modèle de texte", () => {
    expect(neuf("const a = `« ${p().nom} » a ${n} ${b.nom} et ${x + 1}`;", "a.ts")).toBe(
      `const a = tr("« {nom} » a {n} {nom2} et {valeur}", { nom: p().nom, n, nom2: b.nom, valeur: x + 1 });`,
    );
    // La même valeur deux fois : un seul nom.
    expect(neuf("const a = `De ${n} à ${n}`;", "a.ts")).toBe(`const a = tr("De {n} à {n}", { n });`);
  });

  it("garde une phrase entière quand elle contient des valeurs", () => {
    // Comme en JSX, un retour à la ligne avant une valeur n'est pas une espace : `{" "}` la dit.
    expect(neuf(`const a = <p>\n  Reste {n()} sur{" "}\n  {props.total} places\n</p>;`)).toBe(
      `const a = <p>{tr("Reste {n} sur {total} places", { n: n(), total: props.total })}</p>;`,
    );
    expect(neuf(`const a = <p><Icone /> Reste {n()}</p>;`)).toBe(`const a = <p><Icone />{" "}{tr("Reste {n}", { n: n() })}</p>;`);
  });

  it("laisse à la main ce qui se découpe mal", () => {
    const main = [
      "const a = `${n} fichier${n > 1 ? \"s\" : \"\"} à lire`;",
      "const a = <p>Voir <a href=\"x\">le guide</a>.</p>;",
      "const a = <p>Reste <Show when={n}>{n}</Show> à lire</p>;",
      "const a = <p>Reste {liste.map((x) => <b>{x}</b>)} à lire</p>;",
    ];
    for (const s of main) {
      expect(remplacer(s, "a.tsx", "./l")).toBe(s);
      expect(reperer(s, "a.tsx").some((r) => !r.automatique)).toBe(true);
    }
  });
});

describe("les cas du vrai code", () => {
  it("reconnaît ce qui est pour la machine", () => {
    expect(vus('const a = "M12 20V4M5 11l7-7"; const b = `M${x} ${y}L${z}`; const c = "Control+"; const d = "KeyZ"; const e = "AbortError"; const f = "13px \'JetBrains Mono\'";', "a.ts")).toEqual([]);
    expect(vus(`const a = <Icone nom="dossier" />; const b = { mot: "Fini", ton: "danger" }; const c = <input placeholder="https://exemple.org" />;`)).toEqual([["Fini", true]]);
    expect(vus(`x.classList.add("Un mot"); new RegExp("Un été"); refusDe("modèle"); regler("modèle", "Le titre");`, "a.ts")).toEqual([["Le titre", true]]);
  });

  it("voit un mot seul à côté d'un texte", () => {
    expect(vus(`const a = <p>{ok ? "prêt" : "injoignable"}</p>;`)).toEqual([["prêt", true], ["injoignable", true]]);
    expect(vus(`const a = ok ? "Déjà fait" : "fini"; const b = { u: "Un été", v: "marche", w: "éteint" };`, "a.ts")).toEqual([["Déjà fait", true], ["fini", true], ["Un été", true], ["marche", true], ["éteint", true]]);
    expect(vus(`const a = [["Fils", "serie"], ["Bus", "autre"]];`, "a.ts")).toEqual([["Fils", true], ["Bus", true]]);
  });

  it("voit une phrase courte, sans accent", () => {
    expect(vus("const a = `ligne ${n}`; const b = `illisibles : ${l}`; const c = `chip ${x}`; const d = `${n} lignes`;", "a.ts").map(([t]) => t)).toEqual(["ligne {n}", "illisibles : {l}", "{n} lignes"]);
    expect(vus(`sync.edit((d) => f(d), "suppression", "suppression");`, "a.ts")).toEqual([["suppression", true]]);
  });

  it("laisse à la main un accord, un bout de phrase, une clé typée, un texte figé", () => {
    for (const s of [
      'const a = n === 1 ? "1 été" : `${n} étés`;',
      'const a = "Reste " + (n > 1 ? "des étés" : "un été");',
      'const a = `, créé`;',
      'type G = "Créer" | "Aller"; const a: G = "Créer";',
      'const a = "Créer" as const;',
      'const a = "Écris {nom} ici";',
      'const a = "Rien à lire"; const tr = 1;',
      'import { compter } from "./mots"; const a = `${compter(n, "commit")} à pousser`;',
      'const a = <p>Fini<Aide />.</p>;',
      'const a = <p><b>{n}</b> places</p>;',
    ]) {
      expect(remplacer(s, "a.tsx", "./l")).toBe(s);
      const l = reperer(s, "a.tsx");
      expect(l.length > 0 && l.every((r) => !r.automatique), s).toBe(true);
    }
  });

  it("joint une addition de textes", () => {
    expect(neuf(`const a = "Un texte long, " + "sur deux lignes, " + n + ".";`, "a.ts")).toBe(`const a = tr("Un texte long, sur deux lignes, {n}.", { n });`);
  });

  it("garde l'espace et la mise en page autour d'une icône", () => {
    expect(neuf(`const a = <p>\n  <Icone nom="plus" />\n  Nouvelle note\n</p>;`)).toBe(`const a = <p>\n  <Icone nom="plus" />\n  {tr("Nouvelle note")}\n</p>;`);
    expect(neuf(`const a = <p>&nbsp;Voilà&nbsp;</p>;`)).not.toContain("&nbsp;");
  });

  it("complète un import qui existe, et s'écrit sous le commentaire de tête", () => {
    expect(remplacer(`import { region } from "./l";\nconst b = "Été";\n`, "a.ts", "./l")).toBe(`import { region, tr } from "./l";\nconst b = tr("Été");\n`);
    expect(remplacer(`// Un fichier.\n\nconst b = "Été";\n`, "a.ts", "./l")).toBe(`// Un fichier.\n\nimport { tr } from "./l";\n\nconst b = tr("Été");\n`);
  });

  it("excluent la ligne marquée en JSX, même sur plusieurs lignes", () => {
    expect(vus(`const a = <p>\n  {/* pas-un-texte : un nom */}\n  <b>Ada Lovelace</b>\n</p>;`)).toEqual([]);
    expect(vus(`// pas-un-texte : un nom,\n// donné par Git\nconst a = "Ada Lovelace";`, "a.ts")).toEqual([]);
    expect(vus(`// pas-un-texte :\nconst a = "Ada Lovelace";`, "a.ts")).toEqual([["Ada Lovelace", true]]);
  });
});

describe("le contrôle d'une traduction", () => {
  it("veut les mêmes noms et les mêmes balises, et du texte", () => {
    expect(defaut("Voir <a>{nom}</a>", "See <a>{nom}</a>")).toBeNull();
    expect(defaut("Il a {n}", "He has {m}")).toContain("noms différents");
    expect(defaut("Voir <a>x</a>", "See x")).toContain("balises différentes");
    expect(defaut("Fini", " ")).toBe("traduction vide");
  });

  it("veut une forme « other » ; une forme peut taire le nombre", () => {
    expect(defaut("{n} été de {nom}", { one: "One summer of {nom}", other: "{n} summers of {nom}" })).toBeNull();
    expect(defaut("{n} été", { one: "{n} summer" })).toContain("other");
    expect(defaut("{n} été de {nom}", { one: "One summer", other: "{n} summers of {nom}" })).toContain("noms différents");
  });
});

describe("les clés utilisées", () => {
  it("prend les deux textes d'un choix", () => {
    expect(cles(`tr(ok ? "A" : "B")`, "a.ts")).toEqual({ simples: ["A", "B"], accordes: [], variables: 0 });
  });

  it("rend les textes de tr et de trn", () => {
    expect(cles(`tr("A"); trn(n, "{n} b", "{n} bs"); tr("A"); x.tr(1); tr(variable); <p>{tr("C {a}", { a: tr("D") })}</p>`, "a.tsx")).toEqual({
      simples: ["A", "C {a}", "D"],
      accordes: [["{n} b", "{n} bs"]],
      variables: 1,
    });
  });
});

describe("les petits catalogues (docs/langues.md § 5)", () => {
  const source = `import en from "./a.en.json";
const { texte, accord } = traducteur({ en });
texte("Ligne {n} illisible.", { n }); accord(n, "{n} pièce", "{n} pièces");`;
  const fautes = (textes: Record<string, string | Record<string, string>>) => fautesAPart("a.en.json", textes, [{ fichier: "a.ts", source }]);
  const bon = { "Ligne {n} illisible.": "Line {n} cannot be read.", "{n} pièce": { one: "{n} part", other: "{n} parts" } };

  it("ne dit rien d'un catalogue complet", () => {
    expect(fautes(bon)).toEqual([]);
  });

  it("nomme ce qui manque, ce qui est faux et ce qui ne sert plus", () => {
    const { "Ligne {n} illisible.": _, ...reste } = bon;
    expect(fautes(reste).join()).toContain("Ligne {n} illisible.");
    expect(fautes({ ...bon, "Ligne {n} illisible.": "Line {x}." })).toHaveLength(1);
    expect(fautes({ ...bon, "Un vieux texte": "Old" }).join()).toContain("Un vieux texte");
  });
});
