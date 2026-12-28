import { beforeEach, describe, expect, it, vi } from "vitest";

import type { Entree } from "./actions";
import {
  classer,
  cleLieu,
  depart,
  entreesReglages,
  ligneVers,
  lieuxDuProjet,
  lireMemoire,
  lireSaisie,
  motsDe,
  noterEndroit,
  noterUsage,
  poidsDe,
  rangDe,
  veutPalette,
} from "./palette";
import type { ProjectJSON } from "./schema";

const JOUR = 86_400_000;
const entree = (nom: string, plus: Partial<Entree> = {}): Entree => ({ cle: nom, nom, icone: "note", agir: () => {}, ...plus });
const rien = () => 0;
const noms = (l: Entree[]) => l.map((e) => e.nom);

beforeEach(() => localStorage.clear());

describe("classer", () => {
  it("le rang : début puis milieu d'un mot du nom, puis des autres mots", () => {
    const e = entree("Nouvelle note", { mots: "créer idée", detail: "Canevas principal" });
    expect(rangDe(e, ["note"])).toBe(0);
    expect(rangDe(e, ["ouv"])).toBe(1);
    expect(rangDe(e, ["idee"])).toBe(2);
    expect(rangDe(e, ["principal"])).toBe(2);
    expect(rangDe(e, ["reer"])).toBe(3);
    expect(rangDe(e, ["zut"])).toBeNull();
    expect(rangDe(e, [])).toBe(0);
  });

  it("un début qui vient après un milieu compte encore comme un début", () => {
    expect(rangDe(entree("Dénoter une note"), ["note"])).toBe(0);
    expect(rangDe(entree("L'arrêt"), ["arret"])).toBe(0);
    expect(rangDe(entree("x2note"), ["note"])).toBe(1);
  });

  it("plusieurs mots, dans tout ordre : le moins bon fait le rang, un absent écarte", () => {
    const e = entree("Nouvelle note", { mots: "créer" });
    expect(rangDe(e, ["note", "nouv"])).toBe(0);
    expect(rangDe(e, ["cre", "note"])).toBe(2);
    expect(rangDe(e, ["note", "zut"])).toBeNull();
  });

  it("l'arrêt d'urgence n'est en tête que si on l'écrit", () => {
    const l = [entree("Arrêt d'urgence", { cle: "action:arret" }), entree("Réglages")];
    expect(noms(classer(l, "", rien))).toEqual(["Réglages", "Arrêt d'urgence"]);
    expect(noms(classer(l, "", () => 3))).toEqual(["Réglages", "Arrêt d'urgence"]);
    expect(noms(classer(l, "r", rien))).toEqual(["Réglages", "Arrêt d'urgence"]);
    expect(noms(classer(l, "arr", rien))).toEqual(["Arrêt d'urgence"]);
  });

  it("accents, casse et espaces ne comptent pas", () => {
    expect(motsDe("  RÉGLages   du ")).toEqual(["reglages", "du"]);
    expect(motsDe(" ")).toEqual([]);
    expect(noms(classer([entree("Réglages")], "REGL", rien))).toEqual(["Réglages"]);
  });

  it("un début passe avant un milieu, même moins utilisé", () => {
    const l = [entree("Dénoter"), entree("Note")];
    expect(noms(classer(l, "note", (c) => (c === "Dénoter" ? 9 : 0)))).toEqual(["Note", "Dénoter"]);
  });

  it("à rang égal, ce qui sert souvent remonte ; puis le nom qui commence ainsi ; puis l'ordre reçu", () => {
    const l = [entree("Ma note"), entree("Note a"), entree("Note b"), entree("Autre")];
    expect(noms(classer(l, "note", rien))).toEqual(["Note a", "Note b", "Ma note"]);
    expect(noms(classer(l, "note", (c) => ({ "Note b": 1, "Ma note": 2 })[c] ?? 0))).toEqual(["Ma note", "Note b", "Note a"]);
  });

  it("`>` en tête ne garde que les actions", () => {
    expect(lireSaisie("  > note ")).toEqual({ texte: "note", actionsSeules: true });
    expect(lireSaisie(" a > b ")).toEqual({ texte: "a > b", actionsSeules: false });
  });
});

describe("retenir ce qui sert", () => {
  it("rien, ou de l'illisible : rien de retenu", () => {
    expect(lireMemoire()).toEqual({ usages: {}, endroits: [] });
    localStorage.setItem("binome.palette", "{");
    expect(lireMemoire()).toEqual({ usages: {}, endroits: [] });
    localStorage.setItem("binome.palette", '{"endroits":3}');
    expect(lireMemoire()).toEqual({ usages: {}, endroits: [] });
  });

  it("un usage pèse, et deux fois moins après quatorze jours", () => {
    noterUsage("a", 0);
    noterUsage("a", 0);
    noterUsage("b", 0);
    const m = lireMemoire();
    expect(poidsDe(m, 0)("a")).toBe(2);
    expect(poidsDe(m, 14 * JOUR)("a")).toBe(1);
    expect(poidsDe(m, 0)("c")).toBe(0);
    noterUsage("a", 14 * JOUR);
    expect(poidsDe(lireMemoire(), 14 * JOUR)("a")).toBe(2);
  });

  it("l'arrêt d'urgence ne remonte jamais", () => {
    noterUsage("action:arret", 0);
    expect(lireMemoire().usages).toEqual({});
  });

  it("deux cents usages au plus, les plus récents", () => {
    for (let i = 0; i <= 200; i++) noterUsage(`c${i}`, i);
    const { usages } = lireMemoire();
    expect(Object.keys(usages)).toHaveLength(200);
    expect(usages.c0).toBeUndefined();
    expect(usages.c200).toBeDefined();
  });

  it("les endroits : le dernier d'abord, une fois chacun, soixante au plus", () => {
    noterUsage("a", 0);
    for (const c of ["a", "b", "a"]) noterEndroit(c);
    expect(lireMemoire().endroits).toEqual(["a", "b"]);
    expect(lireMemoire().usages.a.n).toBe(1);
    for (let i = 0; i < 70; i++) noterEndroit(`c${i}`);
    expect(lireMemoire().endroits).toHaveLength(60);
    expect(lireMemoire().endroits[0]).toBe("c69");
    noterUsage("a", 0);
    expect(lireMemoire().endroits).toHaveLength(60);
  });

  it("un stockage refusé ne casse rien", () => {
    const non = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("plein");
    });
    expect(() => noterEndroit("a")).not.toThrow();
    non.mockRestore();
  });
});

describe("avant de taper", () => {
  const lieux = ["a", "b", "c", "d", "e", "f", "g"].map((n) => entree(n, { ici: n === "b" }));
  const action = (id: string) => entree(id, { cle: `action:${id}` });

  it("les derniers endroits, sans celui où l'on est ni ceux qui ont disparu, cinq au plus", () => {
    const m = { usages: {}, endroits: ["b", "parti", "g", "f", "e", "d", "c", "a"] };
    expect(noms(depart([], lieux, m, 0).lieux)).toEqual(["g", "f", "e", "d", "c"]);
  });

  it("les actions courantes dans leur ordre, celles qui servent d'abord, sept au plus", () => {
    const actions = ["raccourcis", "audit", "reglages", "note", "modele"].map(action);
    const vide = { usages: {}, endroits: [] };
    expect(noms(depart(actions, [], vide, 0).actions)).toEqual(["note", "modele", "reglages", "raccourcis"]);
    const m = { usages: { "action:audit": { n: 1, quand: 0 }, "action:reglages": { n: 3, quand: 0 } }, endroits: [] };
    expect(noms(depart(actions, [], m, 0).actions)).toEqual(["reglages", "audit", "note", "modele", "raccourcis"]);
    const egales = { usages: { "action:audit": { n: 1, quand: 0 }, "action:reglages": { n: 1, quand: 0 } }, endroits: [] };
    expect(noms(depart(actions, [], egales, 0).actions).slice(0, 2)).toEqual(["reglages", "audit"]);
    const tout = ["note", "modele", "ecrire", "toutVoir", "revoir", "nouveauProjet", "projetModele", "reglages", "raccourcis"].map(action);
    expect(noms(depart(tout, [], vide, 0).actions)).toEqual(noms(tout.slice(0, 7)));
  });
});

describe("où aller dans un projet", () => {
  const st = {
    canvases: { root: { name: "Canevas principal", parent: null }, s: { name: "Idées", parent: "root" }, t: { name: "", parent: "s" } },
    elements: {
      n: { kind: "note", canvas: "s", text: "\n  Premier jet  \nsuite" },
      v: { kind: "note", canvas: "s", text: "  \n " },
      p: { kind: "portal", canvas: "root", text: "Idées", target: "s" },
      k: { kind: "carte", canvas: "root", text: "x".repeat(300) },
      c: { kind: "cadre", canvas: "s", text: "À trier" },
    },
    documents: { d: { title: "Plan", section: "se" }, e: { title: "", section: "zut" } },
    sections: { se: { name: "Notes" } },
    signets: {
      g: { nom: "Vue d'ensemble", canevas: "s", x: 0, y: 0, w: 10, h: 10, ordre: 2 },
      h: { nom: "", canevas: "root", x: 0, y: 0, w: 10, h: 10, ordre: 1 },
      i: { nom: "Orphelin", canevas: "zut", x: 0, y: 0, w: 10, h: 10, ordre: 3 },
    },
  } as unknown as ProjectJSON;
  const aller = { canevas: vi.fn(), carte: vi.fn(), document: vi.fn(), signet: vi.fn() };
  const l = lieuxDuProjet("P", st, { canevas: "s", doc: "d" }, aller);
  const de = (cle: string) => l.find((e) => e.cle === cle)!;

  it("canevas, éléments nommés et documents ; ni la tuile d'un sous-canevas, ni une note vide", () => {
    expect(l.map((e) => e.cle)).toEqual(["canevas:P/root", "canevas:P/s", "canevas:P/t", "signet:P/h", "signet:P/g", "carte:P/n", "carte:P/k", "carte:P/c", "document:P/d", "document:P/e"]);
    expect(cleLieu("P", "carte", "n")).toBe("carte:P/n");
  });

  it("chacun dit son nom et où il est", () => {
    expect(l.map((e) => [e.nom.slice(0, 20), e.detail, e.icone])).toEqual([
      ["Canevas principal", "Canevas", "sousCanevas"],
      ["Idées", "Canevas dans Canevas principal", "sousCanevas"],
      ["Sans nom", "Canevas dans Idées", "sousCanevas"],
      ["Sans nom", "Signet dans Canevas principal", "signet"],
      ["Vue d'ensemble", "Signet dans Idées", "signet"],
      ["Premier jet", "Idées", "note"],
      ["x".repeat(20), "Canevas principal", "carte"],
      ["À trier", "Cadre dans Idées", "cadre"],
      ["Plan", "Notes", "journal"],
      ["Sans titre", "Document", "journal"],
    ]);
    expect(de("carte:P/k").nom).toHaveLength(120);
  });

  it("l'endroit où l'on est se sait, et chacun mène chez lui", () => {
    expect(l.filter((e) => e.ici).map((e) => e.cle)).toEqual(["canevas:P/s", "document:P/d"]);
    de("canevas:P/t").agir();
    de("carte:P/n").agir();
    de("document:P/e").agir();
    de("signet:P/g").agir();
    expect(aller.signet).toHaveBeenCalledWith("g");
    expect(aller.canevas).toHaveBeenCalledWith("t");
    expect(aller.carte).toHaveBeenCalledWith("n");
    expect(aller.document).toHaveBeenCalledWith("e");
  });
});

describe("les réglages", () => {
  it("chaque rubrique et chaque réglage s'ouvre à sa place ; un réglage du nom de sa rubrique ne se répète pas", () => {
    const ouvrir = vi.fn();
    const l = entreesReglages("app", "Réglages", [{ id: "s", nom: "Secrets", icone: "cle", reglages: [{ nom: "Secrets" }, { nom: "Jeton", mots: "api" }] }], ouvrir);
    expect(l.map(({ agir: _, ...e }) => e)).toEqual([
      { cle: "app:s", nom: "Réglages : Secrets", icone: "cle" },
      { cle: "app:s/Jeton", nom: "Jeton", icone: "cle", detail: "Réglages · Secrets", mots: "api" },
    ]);
    l.forEach((e) => e.agir());
    expect(ouvrir.mock.calls).toEqual([["Secrets"], ["Jeton"]]);
  });
});

describe("au clavier", () => {
  it("les flèches tournent en boucle, les pages s'arrêtent aux bouts", () => {
    expect(ligneVers(0, "ArrowDown", 3)).toBe(1);
    expect(ligneVers(2, "ArrowDown", 3)).toBe(0);
    expect(ligneVers(0, "ArrowUp", 3)).toBe(2);
    expect(ligneVers(2, "ArrowUp", 3)).toBe(1);
    expect(ligneVers(1, "PageDown", 20)).toBe(9);
    expect(ligneVers(15, "PageDown", 20)).toBe(19);
    expect(ligneVers(15, "PageUp", 20)).toBe(7);
    expect(ligneVers(3, "PageUp", 20)).toBe(0);
    expect(ligneVers(0, "Home", 3)).toBeNull();
    expect(ligneVers(0, "ArrowDown", 0)).toBeNull();
  });

  it("Ctrl+K ou Cmd+K, seul, et que personne n'a pris", () => {
    const t = (plus: object, saisie = true) =>
      veutPalette({ key: "k", code: "", ctrlKey: true, metaKey: false, altKey: false, shiftKey: false, defaultPrevented: false, ...plus }, null, saisie);
    expect(t({})).toBe(true);
    expect(t({ key: "K" })).toBe(true);
    expect(t({ ctrlKey: false, metaKey: true })).toBe(true);
    for (const non of [{ ctrlKey: false }, { altKey: true }, { shiftKey: true }, { key: "j" }, { defaultPrevented: true }]) expect(t(non)).toBe(false);
    // Réglé sur un signe, il s'écrit dans un champ et sert ailleurs.
    const regles = { emergencyShortcut: "", voiceShortcut: "", captureShortcut: "", shortcuts: { palette: "Maj+P" } };
    const p = { key: "P", code: "KeyP", ctrlKey: false, metaKey: false, altKey: false, shiftKey: true, defaultPrevented: false };
    expect([veutPalette(p, regles, true), veutPalette(p, regles, false)]).toEqual([false, true]);
  });
});
