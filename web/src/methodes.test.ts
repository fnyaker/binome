import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  type Methode,
  type MethodeEntiere,
  NEUVE,
  SOURCES,
  brouillonDe,
  brouillonNeuf,
  carteMethodes,
  champsDifferents,
  cheminDe,
  cleBrouillon,
  cleDe,
  copiesPossibles,
  enListe,
  estMethodes,
  garderVueMethodes,
  groupes,
  lireBrouillon,
  marques,
  motsDe,
  nomDepuis,
  parCle,
  phraseSens,
  phraseUsage,
  phraseVersion,
  refusMethode,
  remplacante,
  versSaisie,
  vueMethodesGardee,
} from "./methodes";

const methode = (m: Partial<Methode> = {}): Methode => ({
  source: "projet",
  nom: "expliquer",
  description: "Présenter un cours.",
  mots: ["notion", "théorème"],
  outils: [],
  rigueur: "rappeler",
  remplacee: false,
  coupee: false,
  aRelire: false,
  probleme: null,
  fichiers: [],
  empreinte: "e1",
  jetons: 320,
  servie: null,
  ...m,
});
const entiere = (m: Partial<MethodeEntiere> = {}): MethodeEntiere => ({ ...methode(), texte: "1. Demande.", brut: "---\nname: expliquer\n---\n1. Demande.", versions: [], ...m });

describe("la carte Méthodes", () => {
  it("se reconnaît à son manifeste", () => {
    expect(estMethodes({ manifeste: { methodes: true } })).toBe(true);
    for (const manifeste of [{ methodes: "oui" }, {}, null, undefined]) expect(estMethodes({ manifeste })).toBe(false);
  });

  it("celle du canevas affiché d'abord", () => {
    const manifeste = { methodes: true };
    const cartes = { x: { canvas: "root" }, a: { canvas: "autre", manifeste }, b: { canvas: "root", manifeste } };
    expect(carteMethodes(cartes, "root")).toBe("b");
    expect(carteMethodes(cartes, "ailleurs")).toBe("a");
    expect(carteMethodes({ x: { canvas: "root" } }, "root")).toBeNull();
  });

  it("nomme une méthode par sa source et son nom", () => {
    expect(cleDe({ source: "commun", nom: "expliquer" })).toBe("commun/expliquer");
    expect(parCle("commun/expliquer")).toEqual({ source: "commun", nom: "expliquer" });
    // Rien d'autre qu'une source connue n'ouvre une méthode.
    expect(NEUVE).toBe("nouvelle");
    for (const cle of [NEUVE, "ailleurs/expliquer", "projet/"]) expect(parCle(cle)).toBeNull();
  });

  it("dit où se trouve un fichier d'une méthode du projet", () => {
    expect(cheminDe("expliquer", "scripts/a.py")).toBe(".agents/skills/expliquer/scripts/a.py");
  });
});

describe("la liste", () => {
  const liste = [
    methode({ nom: "corriger", description: "Trouver la cause d'un bug.", mots: ["erreur"] }),
    methode({ nom: "etrangere", aRelire: true }),
    methode({ nom: "cassee", probleme: "Il manque le nom.", aRelire: true, description: "", mots: [] }),
    methode({ source: "commun", nom: "choisir", description: "Aider à choisir.", mots: [] }),
    methode({ source: "commun", nom: "venue", aRelire: true, mots: [] }),
    methode({ source: "livree" }),
  ];
  const noms = (q: string) => groupes(liste, q).map((g) => [g.titre, g.methodes.map((m) => m.nom)]);

  it("ce qui est à relire en tête, puis par source", () => {
    expect(noms("")).toEqual([
      ["À relire", ["etrangere", "venue"]],
      // Illisible, elle ne s'accepte pas : elle reste à sa place.
      ["De ce projet", ["corriger", "cassee"]],
      ["De tous les projets", ["choisir"]],
      ["Livrées avec Binome", ["expliquer"]],
    ]);
  });

  it("se filtre sur le nom, la description et les mots, sans accent ni ordre", () => {
    expect(noms("  THEOREME ")).toEqual([["À relire", ["etrangere"]], ["Livrées avec Binome", ["expliquer"]]]);
    expect(noms("bug cause")).toEqual([["De ce projet", ["corriger"]]]);
    expect(noms("choisi")).toEqual([["De tous les projets", ["choisir"]]]);
    expect(noms("erreur théorème")).toEqual([]);
    // La fin du nom et le début de la description ne font pas un mot.
    expect(noms("corrigertrouver")).toEqual([]);
  });

  it("dit d'où vient chacune", () => {
    expect(SOURCES.map((s) => [s.source, s.une])).toEqual([["projet", "De ce projet"], ["commun", "De tous les projets"], ["livree", "Livrée avec Binome"]]);
  });

  it("marque ce qui ne sert pas", () => {
    expect(marques(methode())).toEqual([]);
    expect(marques(methode({ aRelire: true, coupee: true, remplacee: true }))).toEqual([
      { texte: "À relire", ton: "attention" },
      { texte: "Coupée", ton: "" },
      { texte: "Remplacée", ton: "" },
    ]);
    expect(marques(methode({ probleme: "x", aRelire: true }))).toEqual([{ texte: "Illisible", ton: "danger" }]);
  });

  it("dit ce qui a servi", () => {
    const maintenant = new Date(2026, 11, 28, 12).getTime();
    const quand = new Date(maintenant - 300_000).toISOString();
    expect(phraseUsage(methode({ jetons: 1 }), maintenant)).toBe("Pas encore lue · environ 1 jeton");
    expect(phraseUsage(methode({ jetons: 0 }), maintenant)).toBe("Pas encore lue");
    expect(phraseUsage(methode({ servie: { fois: 1, quand, agent: "Ada" } }), maintenant)).toBe("Lue 1 fois, par Ada il y a 5 min · environ 320 jetons");
    expect(phraseUsage(methode({ jetons: 1234, servie: { fois: 3, quand, agent: "Ada" } }), maintenant)).toBe(
      `Lue 3 fois, la dernière par Ada il y a 5 min · environ ${(1234).toLocaleString("fr-FR")} jetons`,
    );
  });

  it("dit comment elles se retrouvent", () => {
    expect(phraseSens("pret")).toBe("retrouvées par mots et par sens");
    expect(phraseSens("installation")).toBe("modèle de sens en cours d'installation");
    expect(phraseSens("absent")).toBe("retrouvées par mots");
    expect(phraseSens("eteint")).toBe("retrouvées par mots");
  });

  it("trouve celle qui la remplace", () => {
    const [projet, livree] = [methode(), methode({ source: "livree", remplacee: true })];
    expect(remplacante(livree, [methode({ nom: "autre" }), livree, projet])).toBe(projet);
    expect(remplacante(projet, [projet, livree])).toBeUndefined();
    expect(remplacante(livree, [livree])).toBeUndefined();
  });

  it("se copie là où son nom est libre", () => {
    const livree = methode({ source: "livree" });
    expect(copiesPossibles(livree, [livree])).toEqual(["projet", "commun"]);
    expect(copiesPossibles(livree, [methode(), livree])).toEqual(["commun"]);
    expect(copiesPossibles(methode(), [methode(), methode({ source: "commun", nom: "autre" })])).toEqual(["commun"]);
    // Pas encore relue, ou illisible : elle ne se répand pas.
    expect(copiesPossibles(methode({ aRelire: true }), [])).toEqual([]);
    expect(copiesPossibles(methode({ probleme: "x" }), [])).toEqual([]);
  });
});

describe("écrire une méthode", () => {
  const bon = { ...brouillonNeuf(), nom: "expliquer", description: "Présenter.", texte: "1. Demande." };

  it("fait un nom de ce qu'on tape", () => {
    expect(nomDepuis("  Corriger un Bug ! ")).toBe("corriger-un-bug");
    expect(nomDepuis("Théorème n° 3--bis")).toBe("theoreme-n-3-bis");
    expect(nomDepuis("---")).toBe("");
    // Coupé à 64, jamais sur un tiret.
    expect(nomDepuis("a".repeat(63) + " bcd")).toBe("a".repeat(63));
    expect(nomDepuis("a".repeat(70))).toBe("a".repeat(64));
  });

  it("lit les mots, un par virgule ou par ligne, sans doublon", () => {
    expect(motsDe(" explique, c'est quoi,\nnotion ,, explique")).toEqual(["explique", "c'est quoi", "notion"]);
    expect(motsDe(" , \n")).toEqual([]);
  });

  it("une neuve part vide, dans le projet", () => {
    expect(brouillonNeuf()).toEqual({ source: "projet", nom: "", description: "", mots: "", outils: [], rigueur: "rappeler", texte: "", empreinte: null });
  });

  it("part d'une méthode et redevient ce que le moteur attend", () => {
    const m = entiere({ source: "commun", outils: ["creer_carte"], rigueur: "proposer" });
    const b = brouillonDe(m);
    expect(b).toEqual({
      source: "commun", nom: "expliquer", description: "Présenter un cours.", mots: "notion, théorème",
      outils: ["creer_carte"], rigueur: "proposer", texte: "1. Demande.", empreinte: "e1",
    });
    expect(versSaisie({ ...b, description: " Présenter.\n" })).toEqual({
      description: "Présenter.", mots: ["notion", "théorème"], outils: ["creer_carte"], rigueur: "proposer", texte: "1. Demande.", empreinte: "e1",
    });
  });

  it("dit ce qui manque ou déborde, avant de demander au moteur", () => {
    expect(refusMethode(bon, [])).toBeNull();
    expect(refusMethode({ ...bon, nom: "" }, [])).toBe("Donne-lui un nom.");
    expect(refusMethode({ ...bon, description: " \n" }, [])).toBe("Dis en une phrase à quoi elle sert : c'est ce que l'agent lit d'abord.");
    expect(refusMethode({ ...bon, texte: " " }, [])).toBe("Écris comment s'y prendre.");
    expect(refusMethode({ ...bon, description: "é".repeat(1024) }, [])).toBeNull();
    expect(refusMethode({ ...bon, description: "é".repeat(1025) }, [])).toBe("Description trop longue : 1\u202f024 caractères au plus.");
    // Un caractère hors du plan de base compte pour un.
    expect(refusMethode({ ...bon, texte: "\u{1D54F}".repeat(40_000) }, [])).toBeNull();
    expect(refusMethode({ ...bon, texte: "a".repeat(40_001) }, [])).toBe("Texte trop long : 40\u202f000 caractères au plus.");
    const mots = (n: number) => Array.from({ length: n }, (_, i) => `m${i}`).join(",");
    expect(refusMethode({ ...bon, mots: mots(100) }, [])).toBeNull();
    expect(refusMethode({ ...bon, mots: mots(101) }, [])).toBe("Trop de mots : 100 au plus.");
    expect(refusMethode({ ...bon, mots: `court, ${"a".repeat(60)}` }, [])).toBeNull();
    expect(refusMethode({ ...bon, mots: `court, ${"a".repeat(61)}` }, [])).toBe(`« ${"a".repeat(61)} » est trop long : 60 caractères au plus.`);
    const outils = (n: number) => Array.from({ length: n }, (_, i) => `o${i}`);
    expect(refusMethode({ ...bon, outils: outils(10) }, [])).toBeNull();
    expect(refusMethode({ ...bon, outils: outils(11) }, [])).toBe("Trop d'outils : 10 au plus.");
  });

  it("une neuve ne prend pas un nom déjà pris au même endroit", () => {
    const prises = [methode({ source: "commun" }), methode({ nom: "autre" })];
    expect(refusMethode(bon, prises)).toBeNull();
    expect(refusMethode({ ...bon, source: "commun" }, prises)).toBe("« expliquer » existe déjà ici : choisis un autre nom, ou change celle-là.");
  });

  it("dit ce qui diffère entre deux versions", () => {
    const a = versSaisie(brouillonDe(entiere()));
    expect(champsDifferents(a, { ...a, empreinte: "autre" })).toEqual([]);
    expect(champsDifferents(a, { ...a, description: "x" })).toEqual(["la description"]);
    expect(champsDifferents(a, { ...a, mots: ["notion"], texte: "x" })).toEqual(["les mots", "le texte"]);
    expect(champsDifferents(a, { ...a, outils: ["x"], rigueur: "proposer" })).toEqual(["les outils", "la façon de la donner"]);
  });

  it("dit de qui et de quand est une version", () => {
    const maintenant = new Date(2026, 11, 28, 12).getTime();
    expect(phraseVersion({ id: "v1", quand: new Date(maintenant - 300_000).toISOString(), auteur: "Ada" }, maintenant)).toBe("Ada, il y a 5 min");
  });

  it("met une énumération en français", () => {
    expect(enListe(["a"])).toBe("a");
    expect(enListe(["a", "b"])).toBe("a et b");
    expect(enListe(["a", "b", "c"])).toBe("a, b et c");
  });
});

describe("ce que garde le navigateur", () => {
  beforeEach(() => localStorage.clear());

  it("un texte pas enregistré, relu tel quel", () => {
    const b = { ...brouillonNeuf(), nom: "a", mots: "un, " };
    expect(lireBrouillon(JSON.stringify(b))).toEqual(b);
    for (const brut of ["", "{", "null", "3", '{"texte":3}']) expect(lireBrouillon(brut)).toBeNull();
    expect(cleBrouillon("p1", "projet/a")).toBe("methode.p1.projet/a");
  });

  it("ce que montrait la carte", () => {
    const depart = { q: "", ouverte: null, edition: false };
    expect(vueMethodesGardee("p", "c")).toEqual(depart);
    const v = { q: "bug", ouverte: "projet/corriger", edition: true };
    garderVueMethodes("p", "c", v);
    expect(vueMethodesGardee("p", "c")).toEqual(v);
    expect(vueMethodesGardee("p", "autre")).toEqual(depart);
    expect(vueMethodesGardee("autre", "c")).toEqual(depart);
    // Écrit par une version d'avant : ce qui manque reprend sa valeur de départ.
    localStorage.setItem("binome.methodes.p.c", '{"q":"x"}');
    expect(vueMethodesGardee("p", "c")).toEqual({ ...depart, q: "x" });
  });

  it("un stockage refusé ne gêne pas", () => {
    vi.stubGlobal("localStorage", {
      getItem: () => { throw new Error("refusé"); },
      setItem: () => { throw new Error("plein"); },
    });
    expect(() => garderVueMethodes("p", "c", { q: "x", ouverte: null, edition: false })).not.toThrow();
    expect(vueMethodesGardee("p", "c").q).toBe("");
    vi.unstubAllGlobals();
  });
});
