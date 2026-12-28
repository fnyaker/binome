import { afterEach, describe, expect, it } from "vitest";

import { type Catalogue, LANGUES, choisirLangue, fragments, langue, ouvrirLangue, region, tr, trn } from "./langue";

const EN: Catalogue = {
  Annuler: "Cancel",
  "Passé||temps": "Past",
  "Passé||verbe": "Skipped",
  "{nom} a modifié {fichier}": "{fichier} was changed by {nom}",
  "{n} fichier": { one: "{n} file", other: "{n} files" },
  "{n} fichier de {nom}": { one: "{n} file from {nom}", other: "{n} files from {nom}" },
  "Voir <a>le guide</a>.": "See <a>the guide</a>.",
};

afterEach(() => choisirLangue("fr", {}));

describe("la langue de l'interface", () => {
  it("rend le texte français tant qu'aucune autre langue n'est choisie", () => {
    expect(langue()).toBe("fr");
    expect(tr("Annuler")).toBe("Annuler");
    expect(region()).toBe("fr-FR");
  });

  it("rend la traduction, sinon le texte français", () => {
    choisirLangue("en", EN);
    expect(langue()).toBe("en");
    expect(tr("Annuler")).toBe("Cancel");
    expect(tr("Jamais traduit")).toBe("Jamais traduit");
    // Un nom hérité d'Object n'est pas une traduction.
    expect(tr("constructor")).toBe("constructor");
  });

  it("met les valeurs à leur place, dans l'ordre de chaque langue", () => {
    const valeurs = { nom: "Ada", fichier: "{nom}.md" };
    expect(tr("{nom} a modifié {fichier}", valeurs)).toBe("Ada a modifié {nom}.md");
    choisirLangue("en", EN);
    expect(tr("{nom} a modifié {fichier}", valeurs)).toBe("{nom}.md was changed by Ada");
  });

  it("ne montre rien pour une valeur absente", () => {
    expect(tr("Échec : {raison}.", { raison: null })).toBe("Échec : .");
    expect(tr("Échec : {raison}.", { raison: undefined })).toBe("Échec : .");
    expect(tr("Échec : {raison}.", { raison: 0 })).toBe("Échec : 0.");
  });

  it("laisse les accolades qui ne nomment aucune valeur", () => {
    expect(tr("Écris {json} ici" as string, { autre: 1 })).toBe("Écris {json} ici");
    expect(tr("Écris {json} ici" as string)).toBe("Écris {json} ici");
  });

  it("distingue deux sens d'un même mot, sans montrer la précision", () => {
    expect(tr("Passé||temps")).toBe("Passé");
    choisirLangue("en", EN);
    expect(tr("Passé||temps")).toBe("Past");
    expect(tr("Passé||verbe")).toBe("Skipped");
    expect(tr("Fermé||porte")).toBe("Fermé");
  });

  it("accorde selon les règles de la langue", () => {
    const dit = (n: number) => trn(n, "{n} fichier", "{n} fichiers");
    expect([0, 1, 1.5, 2, 1000000].map(dit)).toEqual(["0 fichier", "1 fichier", "1,5 fichier", "2 fichiers", `${(1000000).toLocaleString("fr-FR")} fichiers`]);
    choisirLangue("en", EN);
    expect([0, 1, 2, 1200].map(dit)).toEqual(["0 files", "1 file", "2 files", "1,200 files"]);
    expect(trn(2, "{n} fichier de {nom}", "{n} fichiers de {nom}", { nom: "Ada" })).toBe("2 files from Ada");
    // Sans traduction, l'accord français reste juste.
    expect(trn(0, "{n} carte", "{n} cartes")).toBe("0 carte");
    expect(trn(2, "{n} carte", "{n} cartes")).toBe("2 cartes");
  });

  it("accorde sans la forme qui manque au catalogue", () => {
    choisirLangue("en", { "{n} carte": { other: "{n} cards" }, "{n} note": "{n} notes" });
    expect(trn(1, "{n} carte", "{n} cartes")).toBe("1 cards");
    expect(trn(1, "{n} note", "{n} notes")).toBe("1 notes");
    // Un pluriel demandé comme un texte simple rend le français.
    expect(tr("{n} carte", { n: 3 })).toBe("3 carte");
  });

  it("découpe un texte autour de ses balises", () => {
    choisirLangue("en", EN);
    expect(fragments(tr("Voir <a>le guide</a>."))).toEqual([{ texte: "See " }, { balise: "a", texte: "the guide" }, { texte: "." }]);
    expect(fragments("a < b <lien>d</lien>")).toEqual([{ texte: "a < b " }, { balise: "lien", texte: "d" }]);
    expect(fragments("")).toEqual([]);
  });

  it("garde la région du navigateur quand elle parle la langue", () => {
    choisirLangue("en", {}, ["fr-CA", "en-GB", "en-US"]);
    expect(region()).toBe("en-GB");
    choisirLangue("fr", {}, ["fr-CA", "en-GB"]);
    expect(region()).toBe("fr-CA");
    choisirLangue("en", {}, ["fr", "en", "eno-XX"]);
    expect(region()).toBe("en-US");
    choisirLangue("fr", {}, ["pas une langue"]);
    expect(region()).toBe("fr-FR");
  });
});

describe("ouvrir une langue", () => {
  it("charge le catalogue de la langue de la page", async () => {
    await ouvrirLangue("en");
    expect(langue()).toBe("en");
    expect(Object.entries(LANGUES).map(([code, l]) => [code, l.nom])).toEqual([["en", "English"], ["fr", "Français"]]);
    await ouvrirLangue("fr");
    expect(langue()).toBe("fr");
  });

  it("prend l'anglais pour une langue inconnue", async () => {
    await ouvrirLangue("tlh");
    expect(langue()).toBe("en");
    await ouvrirLangue("fr");
    await ouvrirLangue("toString");
    expect(langue()).toBe("en");
  });
});
