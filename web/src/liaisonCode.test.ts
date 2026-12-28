import { describe, expect, it, vi } from "vitest";

import { garderVueCode, liaisonDe, ouvrirSource, raisonFermee, vueCodeGardee } from "./liaisonCode";
import type { Resultat } from "./connaissances";
import type { ProjectSync } from "./sync";

describe("le lien entre le fil et la carte Code", () => {
  it("est le même pour tous ceux d'un projet, et chaque demande est neuve", () => {
    const sync = {} as ProjectSync;
    const l = liaisonDe(sync);
    expect(liaisonDe(sync)).toBe(l);
    expect(liaisonDe({} as ProjectSync)).not.toBe(l);
    expect(l.demande()).toBeNull();
    l.montrer("c1", "a.rs", { de: 3, a: 4 });
    expect(l.demande()).toEqual({ n: 1, carte: "c1", chemin: "a.rs", lignes: { de: 3, a: 4 } });
    l.montrer("c1", "a.rs");
    expect(l.demande()).toEqual({ n: 2, carte: "c1", chemin: "a.rs", lignes: undefined });
  });

  it("retient ce qu'une carte Connaissances doit montrer, puis l'oublie", () => {
    const l = liaisonDe({} as ProjectSync);
    expect([l.noteVoulue(), l.conversationVoulue()]).toEqual([null, null]);
    l.montrerNote({ carte: "c1", id: "n1" });
    l.montrerConversation({ carte: "c1", id: "7", message: 12 });
    expect([l.noteVoulue(), l.conversationVoulue()]).toEqual([{ carte: "c1", id: "n1" }, { carte: "c1", id: "7", message: 12 }]);
    l.montrerConversation(null);
    expect(l.conversationVoulue()).toBeNull();
  });

  it("sans projet affiché, ne fait rien ; affiché, transmet", () => {
    const l = liaisonDe({} as ProjectSync);
    const item = { id: "a:L1", kind: "code", title: "a:L1", text: "x" } as const;
    l.ouvrir("a");
    l.citer(item);
    l.parler();
    l.enCarte("a");
    expect(l.modele("tableau", "a.csv")).toBeUndefined();
    const avec = { modele: "bureau:classeur", parametre: "fichier" };
    expect(l.avecPlugin(avec, "a.xlsx", "c1")).toBeUndefined();
    l.regler("x");
    l.reglerApplication("x");
    expect(l.archive()).toBe(false);
    l.aller({ t: "carte", id: "x" });
    expect(l.sansHistorique()).toBe(false);
    expect(l.enCopie()).toBe(false);
    const branches = {
      ouvrir: vi.fn(),
      citer: vi.fn(),
      parler: vi.fn(),
      sansHistorique: () => true,
      enCarte: vi.fn(),
      modele: vi.fn(async () => {}),
      avecPlugin: vi.fn(async () => {}),
      enCopie: () => true,
      regler: vi.fn(),
      reglerApplication: vi.fn(),
      archive: () => true,
      aller: vi.fn(),
    };
    l.brancher(branches);
    l.ouvrir("a", { de: 1, a: 2 });
    l.citer(item);
    expect(branches.ouvrir.mock.calls).toEqual([["a", { de: 1, a: 2 }]]);
    expect(branches.citer.mock.calls).toEqual([[item, []]]);
    l.parler();
    expect(branches.parler).toHaveBeenCalledTimes(1);
    expect(l.sansHistorique()).toBe(true);
    l.enCarte("a.pdf", { page: 2 });
    expect(branches.enCarte.mock.calls).toEqual([["a.pdf", { page: 2 }]]);
    void l.modele("tableau", "a.csv", "c1");
    expect(branches.modele.mock.calls).toEqual([["tableau", "a.csv", "c1"]]);
    void l.avecPlugin(avec, "a.xlsx", "c1");
    expect(branches.avecPlugin.mock.calls).toEqual([[avec, "a.xlsx", "c1"]]);
    expect(l.enCopie()).toBe(true);
    l.regler("x");
    expect(branches.regler.mock.calls).toEqual([["x"]]);
    l.reglerApplication("y");
    expect(branches.reglerApplication.mock.calls).toEqual([["y"]]);
    expect(l.archive()).toBe(true);
    l.aller({ t: "message", id: "m1" });
    expect(branches.aller.mock.calls).toEqual([[{ t: "message", id: "m1" }]]);
  });

  it("une carte Fichier va où on le lui demande, une fois par demande", () => {
    const l = liaisonDe({} as ProjectSync);
    expect(l.demandeFichier()).toBeNull();
    l.montrerFichier("f1", { page: 2 });
    expect(l.demandeFichier()).toEqual({ n: 1, carte: "f1", endroit: { page: 2 } });
    l.montrerFichier("f1", {});
    expect(l.demandeFichier()).toEqual({ n: 2, carte: "f1", endroit: {} });
  });
});

describe("chercher depuis la barre du canevas", () => {
  it("donne la main au champ de cette carte, une fois", () => {
    const l = liaisonDe({} as ProjectSync);
    expect(l.aChercher()).toBeNull();
    l.chercherDans("c1");
    expect(l.aChercher()).toBe("c1");
    l.chercherDans(null);
    expect(l.aChercher()).toBeNull();
  });
});

describe("ce que montrait la carte", () => {
  it("se retrouve en revenant, carte par carte", () => {
    localStorage.clear();
    const depart = { onglet: "fichiers", chemin: null, suivre: true, ouverts: [] };
    expect(vueCodeGardee("p", "c")).toEqual(depart);
    garderVueCode("p", "c", { onglet: "git", chemin: "a.rs", suivre: false, ouverts: ["src"] });
    expect(vueCodeGardee("p", "c")).toEqual({ onglet: "git", chemin: "a.rs", suivre: false, ouverts: ["src"] });
    expect(vueCodeGardee("p", "d")).toEqual(depart);
    expect(vueCodeGardee("q", "c")).toEqual(depart);
  });

  it("un stockage illisible ou plein ne gêne pas", () => {
    localStorage.setItem("binome.code.p.x", "{");
    expect(vueCodeGardee("p", "x").onglet).toBe("fichiers");
    localStorage.setItem("binome.code.p.x", "null");
    expect(vueCodeGardee("p", "x").suivre).toBe(true);
    const plein = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("plein");
    });
    garderVueCode("p", "x", vueCodeGardee("p", "x"));
    plein.mockRestore();
  });
});

describe("la source d'un résultat de recherche", () => {
  const projet = () => ({ state: { elements: { e: {} }, documents: {} } }) as unknown as ProjectSync;
  const r = (p: Partial<Resultat>) =>
    ({ type: "carte", cible: "e", ref: "e", titre: "", extrait: "", chemin: null, lignes: null, page: null, secondes: null, carte: null, ...p }) as Resultat;

  it("dit pourquoi elle ne s'ouvre pas", () => {
    const sync = projet();
    expect(raisonFermee(sync, r({}))).toBeNull();
    expect(raisonFermee(sync, r({ cible: "x" }))).toBe("Cette carte n'existe plus.");
    expect(raisonFermee(sync, r({ type: "document", cible: "d" }))).toBe("Ce document n'existe plus.");
    expect(raisonFermee(sync, r({ cible: null }))).toBe("Cette source ne s'ouvre pas d'ici.");
  });

  it("y mène : un fichier dans sa carte, le reste à sa place", () => {
    const sync = projet();
    const branches = { enCarte: vi.fn(), aller: vi.fn() };
    liaisonDe(sync).brancher(branches as never);
    ouvrirSource(sync, r({}));
    expect(branches.aller.mock.calls).toEqual([[{ t: "carte", id: "e" }]]);
    ouvrirSource(sync, r({ type: "fichier", chemin: "a.pdf", page: 2 }));
    expect(branches.enCarte.mock.calls).toEqual([["a.pdf", { page: 2 }]]);
  });
});
