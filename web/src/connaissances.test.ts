import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  type EtatConnaissances,
  type Resultat,
  SOURCES,
  TEXTE_MAX,
  TITRE_MAX,
  absente,
  carteConnaissances,
  cibleDe,
  citerResultat,
  creerChercheur,
  estConnaissances,
  garderVueConnaissances,
  lignesDe,
  modeleSens,
  morceaux,
  phraseEcart,
  phraseEtat,
  phraseSens,
  placeDe,
  refusNote,
  rang,
  souvenirs,
  reste,
  totalEcartes,
  vueConnaissancesGardee,
} from "./connaissances";
import type { VoiceModel } from "./api";

const r = (p: Partial<Resultat>): Resultat => ({
  ref: "notes.md:3-9",
  type: "fichier",
  titre: "Notes",
  extrait: "le banc d'essai",
  marques: [],
  chemin: null,
  lignes: null,
  page: null,
  canevas: null,
  cible: null,
  auteur: null,
  quand: null,
  par: ["mots"],
  ...p,
});
const etat = (p: Partial<EtatConnaissances> = {}): EtatConnaissances => ({
  actif: true,
  passages: 12,
  reste: 0,
  plein: false,
  sens: "pret",
  sensReste: 0,
  ecartes: [],
  erreur: null,
  ...p,
});

describe("la carte", () => {
  it("nomme et dessine chaque sorte de source", () => {
    expect(SOURCES.map((s) => [s.type, s.nom, s.icone])).toEqual([
      ["fichier", "Fichiers", "document"],
      ["carte", "Cartes", "carte"],
      ["document", "Documents", "journal"],
      ["message", "Messages", "fil"],
      ["memoire", "Mémoire", "idee"],
      ["conversation", "ChatGPT et Claude", "fil"],
    ]);
  });

  it("se reconnaît à son manifeste", () => {
    expect(estConnaissances({ manifeste: { connaissances: true } })).toBe(true);
    expect(estConnaissances({ manifeste: { connaissances: "oui" } })).toBe(false);
    expect(estConnaissances({ manifeste: { fichier: true } })).toBe(false);
    expect(estConnaissances({ manifeste: null })).toBe(false);
    expect(estConnaissances({})).toBe(false);
  });
  it("se trouve d'abord sur le canevas affiché", () => {
    const manifeste = { connaissances: true };
    const elements = { n: { canvas: "root" }, a: { canvas: "autre", manifeste }, b: { canvas: "root", manifeste } };
    expect(carteConnaissances(elements, "root")).toBe("b");
    expect(carteConnaissances(elements, "vide")).toBe("a");
    expect(carteConnaissances({ n: elements.n }, "root")).toBeNull();
  });
});

describe("les mots en évidence", () => {
  const m = (extrait: string, marques: [number, number][]) => morceaux(extrait, marques).map((x) => (x.marque ? `[${x.texte}]` : x.texte)).join("");
  it("découpe l'extrait sans rien perdre", () => {
    expect(morceaux("abc", [])).toEqual([{ texte: "abc", marque: false }]);
    expect(morceaux("", [])).toEqual([]);
    expect(m("le banc d'essai", [[3, 7]])).toBe("le [banc] d'essai");
    expect(m("banc", [[0, 4]])).toBe("[banc]");
    expect(m("un banc, un banc", [[12, 16], [3, 7]])).toBe("un [banc], un [banc]");
  });
  it("compte en unités UTF-16", () => {
    expect(m("𝄞 banc", [[3, 7]])).toBe("𝄞 [banc]");
  });
  it("ne se laisse pas tromper par des marques fausses", () => {
    expect(m("banc", [[2, 9]])).toBe("ba[nc]");
    expect(m("banc", [[-3, 2]])).toBe("[ba]nc");
    expect(m("banc", [[2, 2], [3, 1]])).toBe("banc");
    expect(m("banc", [[7, 9]])).toBe("banc");
    expect(m("banc", [[0, 3], [1, 4]])).toBe("[ban][c]");
    expect(m("banc", [[0, 3], [1, 2]])).toBe("[ban]c");
  });
});

describe("où vit un résultat", () => {
  const p = {
    canvases: { root: { name: "Canevas principal" }, c2: { name: "Étude" }, c3: { name: "" } },
    documents: { d1: { title: "Plan", section: "s1" }, d2: { title: "Seul", section: "sx" } },
    sections: { s1: { name: "Mécanique" } },
  };
  const messages = [
    { id: "m1", channel: "fil" },
    { id: "m2", channel: "k1" },
    { id: "m3", channel: "perdu" },
  ];
  const place = (x: Partial<Resultat>) => placeDe(r(x), p, { messages, channels: [{ id: "k1", name: "Ada · Bob" }] }, Date.parse("2026-12-26T12:00:00Z"));
  it("un fichier : son chemin, ses lignes ou sa page", () => {
    expect(place({ chemin: "src/a.rs", lignes: [10, 24] })).toBe("src/a.rs:10-24");
    expect(place({ chemin: "src/a.rs", lignes: [10, 10] })).toBe("src/a.rs:10");
    expect(place({ chemin: "rapport.pdf", page: 3 })).toBe("rapport.pdf p.3");
    expect(place({ chemin: "a.xlsx" })).toBe("a.xlsx");
    expect(place({ ref: "perdu" })).toBe("perdu");
  });
  it("une carte : son canevas", () => {
    expect(place({ type: "carte", canevas: "c2" })).toBe("Étude");
    expect(place({ type: "carte", canevas: "c3" })).toBe("Sans nom");
    expect(place({ type: "carte", canevas: "parti" })).toBe("Carte");
    expect(place({ type: "carte" })).toBe("Carte");
  });
  it("un document : sa section", () => {
    expect(place({ type: "document", cible: "d1" })).toBe("Mécanique");
    expect(place({ type: "document", cible: "d2" })).toBe("Document");
    expect(place({ type: "document", cible: "parti" })).toBe("Document");
    expect(place({ type: "document" })).toBe("Document");
  });
  it("un message : son canal, son auteur, sa date", () => {
    const quand = "2026-12-26T11:55:00Z";
    expect(place({ type: "message", cible: "m1", auteur: "Ada", quand })).toBe("Fil · Ada · il y a 5 min");
    expect(place({ type: "message", cible: "m2", auteur: "Ada", quand })).toBe("Ada · Bob · Ada · il y a 5 min");
    expect(place({ type: "message", cible: "m3", auteur: null, quand: null })).toBe("Conversation");
    expect(place({ type: "message", cible: "vieux", auteur: "Bob" })).toBe("Conversation · Bob");
  });
  it("une note de la mémoire : qui l'a écrite", () => {
    expect(place({ type: "memoire", cible: "n1", auteur: "Bob" })).toBe("Mémoire · Bob");
  });
  it("une conversation importée : son service et sa date", () => {
    expect(place({ type: "conversation", cible: "7", auteur: "Claude", quand: "2026-12-26T11:55:00Z" })).toBe("Claude · il y a 5 min");
    expect(place({ type: "conversation", cible: "7", auteur: "Claude", quand: "" })).toBe("Claude");
    expect(cibleDe(r({ type: "conversation", cible: "7", page: 12 }))).toEqual({ t: "conversation", id: "7", message: 12 });
    expect(cibleDe(r({ type: "conversation", cible: "7" }))).toEqual({ t: "conversation", id: "7", message: 1 });
    expect(cibleDe(r({ type: "conversation" }))).toBeNull();
    expect(SOURCES.at(-1)).toEqual({ type: "conversation", nom: "ChatGPT et Claude", icone: "fil" });
  });
});

describe("ouvrir la source", () => {
  it("dit où aller", () => {
    expect(cibleDe(r({ chemin: "a.rs", lignes: [3, 9] }))).toEqual({ t: "fichier", chemin: "a.rs", endroit: { lignes: { de: 3, a: 9 } } });
    expect(cibleDe(r({ chemin: "a.pdf", page: 2 }))).toEqual({ t: "fichier", chemin: "a.pdf", endroit: { page: 2 } });
    expect(cibleDe(r({ chemin: "a.xlsx" }))).toEqual({ t: "fichier", chemin: "a.xlsx", endroit: undefined });
    for (const type of ["carte", "document", "message", "memoire"] as const)
      expect(cibleDe(r({ type, cible: "x" }))).toEqual({ t: type, id: "x" });
  });
  it("un résultat sans cible ne s'ouvre pas", () => {
    expect(cibleDe(r({ chemin: null }))).toBeNull();
    expect(cibleDe(r({ type: "carte", cible: null }))).toBeNull();
  });
  it("dit pourquoi une source a disparu", () => {
    const la = { elements: { e: 1 }, documents: { d: 1 } };
    const dit = (t: "carte" | "document" | "message" | "memoire", id: string) => absente({ t, id }, la);
    expect(dit("carte", "e")).toBeNull();
    expect(dit("carte", "x")).toBe("Cette carte n'existe plus.");
    expect(dit("document", "d")).toBeNull();
    expect(dit("document", "e")).toBe("Ce document n'existe plus.");
    // Trop ancien pour être déjà là : le fil va le chercher.
    expect(dit("message", "x")).toBeNull();
    expect(dit("memoire", "x")).toBeNull();
    expect(absente({ t: "fichier", chemin: "x" }, la)).toBeNull();
  });
});

describe("citer dans le fil", () => {
  it("un fichier donne une pastille qui y ramène", () => {
    expect(citerResultat(r({ ref: "a.rs:3-9", chemin: "a.rs", lignes: [3, 9], extrait: "let x" }))).toEqual({
      id: "a.rs:3-9",
      kind: "code",
      title: "a.rs:L3-9",
      text: "let x\n(Source : a.rs:3-9 ; lire_source donne la suite.)",
    });
    expect(citerResultat(r({ chemin: "a.pdf", page: 2 }))).toMatchObject({ kind: "code", title: "a.pdf p.2" });
    expect(citerResultat(r({ chemin: "a.xlsx" }))).toMatchObject({ kind: "code", title: "a.xlsx" });
  });
  it("le reste garde son titre", () => {
    const c = (type: Resultat["type"], titre = "T") => citerResultat(r({ type, titre, ref: `${type}:x`, cible: "x" }));
    expect(c("carte")).toMatchObject({ id: "carte:x", kind: "note", title: "T" });
    expect(c("document")).toMatchObject({ id: "document:x", kind: "document", title: "T" });
    expect(c("message")).toMatchObject({ kind: "note" });
    expect(c("memoire")).toMatchObject({ kind: "note" });
    expect(c("carte", "").title).toBe("carte:x");
  });
});

describe("l'état de l'index", () => {
  it("se dit en une phrase", () => {
    expect(phraseEtat(etat())).toBe("12 passages");
    expect(phraseEtat(etat({ passages: 1 }))).toBe("1 passage");
    expect(phraseEtat(etat({ passages: 12345 })).replace(/\s/g, " ")).toBe("12 345 passages");
    expect(phraseEtat(etat({ passages: 0 }))).toBe("Rien à chercher pour l'instant");
    expect(phraseEtat(etat({ passages: 12, reste: 3 }))).toBe("12 passages, lecture en cours (reste 3)");
    expect(phraseEtat(etat({ passages: 0, reste: 1 }))).toBe("Lecture du projet en cours (reste 1)");
    expect(phraseEtat(etat({ plein: true }))).toBe("12 passages, index plein");
    expect(phraseEtat(etat({ passages: 1, plein: true }))).toBe("1 passage, index plein");
    expect(phraseEtat(etat({ passages: 1, reste: 3 }))).toBe("1 passage, lecture en cours (reste 3)");
    expect(phraseEtat(etat({ plein: true, reste: 2 }))).toBe("12 passages, index plein");
  });
  it("dit où en est la recherche par le sens", () => {
    expect(phraseSens(etat({ sens: "pret" }))).toBe("par mots et par sens");
    expect(phraseSens(etat({ sens: "calcul", sensReste: 40 }))).toBe("sens en préparation (reste 40)");
    expect(phraseSens(etat({ sens: "installation" }))).toBe("par mots");
    expect(phraseSens(etat({ sens: "absent" }))).toBe("par mots");
    expect(phraseSens(etat({ sens: "eteint" }))).toBe("par mots");
  });
  it("compte ce qui est écarté", () => {
    expect(totalEcartes(etat())).toBe(0);
    expect(totalEcartes(etat({ ecartes: [{ raison: "secret", nombre: 2 }, { raison: "trop gros", nombre: 3 }] }))).toBe(5);
  });
});

describe("le modèle de sens", () => {
  const m = (p: Partial<VoiceModel>) => ({ id: "x", usage: "transcription", state: "absent", ...p }) as VoiceModel;
  it("se prend dans le catalogue de la voix", () => {
    expect(modeleSens([m({}), m({ id: "g", usage: "sens" })])?.id).toBe("g");
    expect(modeleSens([m({})])).toBeUndefined();
  });
});

describe("la recherche au fil de la frappe", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());
  function essai() {
    const attentes: { q: string; types: string[]; ok: (v: string) => void; non: (e: Error) => void }[] = [];
    const dit: string[] = [];
    const c = creerChercheur<string>({
      chercher: (q, types) => new Promise((ok, non) => attentes.push({ q, types, ok, non })),
      debut: () => dit.push("debut"),
      fin: (v) => dit.push(`fin ${v}`),
      echec: (e) => dit.push(`echec ${e}`),
    });
    return { c, attentes, dit };
  }
  it("attend une pause, puis cherche une fois", async () => {
    const { c, attentes, dit } = essai();
    c.demander("b", []);
    vi.advanceTimersByTime(100);
    c.demander("ba", ["carte"]);
    expect(dit).toEqual(["debut", "debut"]);
    vi.advanceTimersByTime(149);
    expect(attentes).toEqual([]);
    vi.advanceTimersByTime(1);
    expect(attentes.map((a) => [a.q, a.types])).toEqual([["ba", ["carte"]]]);
    attentes[0].ok("un");
    await vi.runAllTimersAsync();
    expect(dit.at(-1)).toBe("fin un");
  });
  it("ignore la réponse d'une question dépassée, bonne ou mauvaise", async () => {
    const { c, attentes, dit } = essai();
    c.demander("a", [], 0);
    vi.advanceTimersByTime(0);
    c.demander("ab", [], 0);
    vi.advanceTimersByTime(0);
    c.demander("abc", [], 0);
    vi.advanceTimersByTime(0);
    attentes[2].ok("trois");
    attentes[0].ok("un");
    attentes[1].non(new Error("deux"));
    await vi.runAllTimersAsync();
    expect(dit.filter((d) => d !== "debut")).toEqual(["fin trois"]);
  });
  it("une question vidée n'aboutit pas", async () => {
    const { c, attentes, dit } = essai();
    c.demander("a", [], 0);
    vi.advanceTimersByTime(0);
    c.arreter();
    attentes[0].ok("un");
    c.demander("b", []);
    c.arreter();
    await vi.runAllTimersAsync();
    expect(attentes.length).toBe(1);
    expect(dit).toEqual(["debut", "debut"]);
  });
  it("dit l'échec de la question en cours", async () => {
    const { c, attentes, dit } = essai();
    c.demander("a", [], 0);
    vi.advanceTimersByTime(0);
    attentes[0].non(new Error("panne"));
    await vi.runAllTimersAsync();
    expect(dit).toEqual(["debut", "echec panne"]);
  });
});

describe("les flèches", () => {
  it("vont du champ aux résultats, et reviennent", () => {
    expect(rang(-1, "ArrowDown", 3)).toBe(0);
    expect(rang(1, "ArrowDown", 3)).toBe(2);
    expect(rang(2, "ArrowDown", 3)).toBe(2);
    expect(rang(0, "ArrowUp", 3)).toBe(-1);
    expect(rang(2, "ArrowUp", 3)).toBe(1);
    expect(rang(-1, "ArrowUp", 3)).toBeNull();
    expect(rang(1, "Home", 3)).toBe(0);
    expect(rang(0, "End", 3)).toBe(2);
  });
  it("laissent au champ les touches qui sont à lui", () => {
    expect(rang(-1, "Home", 3)).toBeNull();
    expect(rang(-1, "End", 3)).toBeNull();
    expect(rang(-1, "ArrowDown", 0)).toBeNull();
    expect(rang(0, "a", 3)).toBeNull();
  });
});

describe("ce qui est écarté", () => {
  it("se lit pour un comme pour mille", () => {
    expect(phraseEcart({ raison: "fichiers de secrets", nombre: 1 })).toBe("Fichiers de secrets : 1");
    expect(phraseEcart({ raison: "illisibles", nombre: 1200 })).toBe(`Illisibles : ${(1200).toLocaleString("fr-FR")}`);
  });
});

describe("les notes de la mémoire", () => {
  const n = (quand: string, epingle = false) => ({ titre: "T", texte: "t", auteur: "Ada", quand, epingle });
  it("les épinglées d'abord, puis les plus récentes", () => {
    expect(souvenirs({ a: n("1"), b: n("3"), c: n("2", true), d: n("3"), e: n("0", true) }).map((x) => x.id)).toEqual(["c", "e", "b", "d", "a"]);
    expect(souvenirs({ d: n("3"), b: n("3") }).map((x) => x.id)).toEqual(["b", "d"]);
    expect(souvenirs({ a: n("1") })).toEqual([{ id: "a", ...n("1") }]);
    expect(souvenirs(undefined)).toEqual([]);
  });
});

describe("une note de la mémoire", () => {
  it("a un titre et un texte, dans leurs limites", () => {
    expect([TITRE_MAX, TEXTE_MAX]).toEqual([80, 2000]);
    expect(refusNote("Titre", "Texte")).toBeNull();
    expect(refusNote("  ", "Texte")).toBe("Donne-lui un titre.");
    expect(refusNote("Titre", " \n")).toBe("Écris ce qu'il faut retenir.");
    expect(refusNote("x".repeat(80), "y".repeat(2000))).toBeNull();
    expect(refusNote("x".repeat(81), "y")).toBe("Titre trop long : 80 caractères au plus.");
    expect(refusNote("x", "y".repeat(2001))).toBe("Texte trop long : 2000 caractères au plus.");
    // Un caractère hors du plan de base n'en fait qu'un, comme au moteur.
    expect(refusNote("𝄞".repeat(80), "y")).toBeNull();
    expect(refusNote(` ${"x".repeat(80)} `, "y")).toBeNull();
    // Une correction n'ajoute pas de note.
    expect(refusNote("x", "y", 199)).toBeNull();
    expect(refusNote("x", "y", 200)).toMatch(/^La mémoire est pleine \(200 notes\)/);
  });
  it("dit ce qui reste à écrire, près de la limite", () => {
    expect(reste("y".repeat(1799))).toBeNull();
    expect(reste("y".repeat(1800))).toBe(200);
    expect(reste("y".repeat(2003))).toBe(-3);
  });
});

describe("les motifs écartés", () => {
  it("se lisent un par ligne", () => {
    expect(lignesDe("a/**\n\n  *.log \r\n")).toEqual(["a/**", "*.log"]);
    expect(lignesDe("")).toEqual([]);
  });
});

describe("ce que montrait la carte", () => {
  beforeEach(() => localStorage.clear());
  it("se retrouve", () => {
    expect(vueConnaissancesGardee("p", "c")).toEqual({ onglet: "chercher", q: "", types: [] });
    garderVueConnaissances("p", "c", { onglet: "memoire", q: "banc", types: ["carte"] });
    expect(vueConnaissancesGardee("p", "c")).toEqual({ onglet: "memoire", q: "banc", types: ["carte"] });
    expect(vueConnaissancesGardee("p", "autre").q).toBe("");
    expect(vueConnaissancesGardee("autre", "c").q).toBe("");
  });
  it("repart du début si le navigateur a gardé autre chose", () => {
    localStorage.setItem("binome.connaissances.p.c", "{");
    expect(vueConnaissancesGardee("p", "c").onglet).toBe("chercher");
  });
  it("se passe d'un stockage plein", () => {
    const plein = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("plein");
    });
    expect(() => garderVueConnaissances("p", "c", { onglet: "memoire", q: "", types: [] })).not.toThrow();
    plein.mockRestore();
  });
});
