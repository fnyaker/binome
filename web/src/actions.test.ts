import { createRoot, createSignal } from "solid-js";
import { describe, expect, it, vi } from "vitest";

import { ACTIONS, type Action, type Entree, actionsOffertes, lieuxOfferts, offrir, projetOffert, touchesDe } from "./actions";

const REGLES = { emergencyShortcut: "Ctrl+Alt+K", voiceShortcut: "Alt+V", captureShortcut: "", shortcuts: { dupliquer: "Alt+D" } };
const entree = (cle: string): Entree => ({ cle, nom: cle, icone: "note", agir: () => {} });
const noms = () => actionsOffertes(null).map((a) => a.nom);

/** Un écran, et de quoi le fermer. */
const ecran = (o: Parameters<typeof offrir>[0]) => createRoot((fermer) => (offrir(o), fermer));

describe("la liste des actions", () => {
  it("chacune a un id et un nom à elle", () => {
    expect(new Set(ACTIONS.map((a) => a.id)).size).toBe(ACTIONS.length);
    expect(new Set(ACTIONS.map((a) => a.nom)).size).toBe(ACTIONS.length);
  });

  it("chacune se fait dans la palette ou montre ses touches", () => {
    for (const a of ACTIONS as readonly Action[]) expect(a.icone ?? a.touches, a.id).toBeTruthy();
  });

  it("l'arrêt d'urgence n'est jamais la première : Entrée, sans rien écrire, ne l'atteint pas", () => {
    expect((ACTIONS as readonly Action[]).find((a) => a.icone)!.id).toBe("raccourcis");
  });

  it("ses touches : les siennes, ou celles que l'humain a réglées", () => {
    const de = (id: string) => (ACTIONS as readonly Action[]).find((a) => a.id === id)!;
    expect(touchesDe(de("annuler"), null)).toBe("Ctrl+Z");
    expect(touchesDe(de("annuler"), REGLES)).toBe("Ctrl+Z");
    expect(touchesDe(de("dupliquer"), REGLES)).toBe("Alt+D");
    expect(touchesDe(de("arret"), REGLES)).toBe("Ctrl+Alt+K");
    expect(touchesDe(de("arret"), null)).toBeNull();
    expect(touchesDe(de("capturer"), REGLES)).toBeNull();
    expect(touchesDe(de("reglages"), REGLES)).toBeNull();
  });
});

describe("ce que l'écran offre", () => {
  it("rien d'offert : rien à faire, nulle part où aller", () => {
    expect(actionsOffertes(REGLES)).toEqual([]);
    expect(lieuxOfferts()).toEqual([]);
  });

  it("dans l'ordre de la liste, avec ce qu'il faut pour chercher, tant que l'écran est là", () => {
    const agir = vi.fn();
    const fermer = ecran({ gestes: { note: agir, arret: () => {} } });
    const [arret, note] = actionsOffertes(REGLES);
    expect(arret).toMatchObject({ cle: "action:arret", nom: "Arrêt d'urgence", icone: "arret", touches: "Ctrl+Alt+K" });
    expect(note).toMatchObject({ cle: "action:note", nom: "Nouvelle note", touches: "Double-clic" });
    expect(note.mots).toContain("idée");
    note.agir();
    expect(agir).toHaveBeenCalledOnce();
    fermer();
    expect(noms()).toEqual([]);
  });

  it("une action sans objet ici ne se montre pas", () => {
    const [si, setSi] = createSignal(false);
    const agir = vi.fn();
    const fermer = ecran({ gestes: { annuler: { si, agir } } });
    expect(noms()).toEqual([]);
    setSi(true);
    expect(noms()).toEqual(["Annuler"]);
    actionsOffertes(null)[0].agir();
    expect(agir).toHaveBeenCalledOnce();
    fermer();
  });

  it("un geste de la main ne se fait pas depuis la palette", () => {
    const fermer = ecran({ gestes: { pousser: () => {} } });
    expect(noms()).toEqual([]);
    fermer();
  });

  it("deux écrans offrent la même : le dernier ouvert la fait, l'autre la reprend", () => {
    const [un, deux] = [vi.fn(), vi.fn()];
    const fermerUn = ecran({ gestes: { reglages: un } });
    const fermerDeux = ecran({ gestes: { reglages: deux } });
    expect(noms()).toEqual(["Réglages"]);
    actionsOffertes(null)[0].agir();
    fermerDeux();
    actionsOffertes(null)[0].agir();
    expect([un.mock.calls.length, deux.mock.calls.length]).toEqual([1, 1]);
    fermerUn();
  });

  it("les listes du projet suivent les actions ; les lieux sont à part", () => {
    const fermer = ecran({ gestes: { note: () => {} }, autres: () => [entree("modele:a")], lieux: () => [entree("canevas:a")] });
    const autre = ecran({ lieux: () => [entree("projet:b")] });
    expect(actionsOffertes(null).map((a) => a.cle)).toEqual(["action:note", "modele:a"]);
    expect(lieuxOfferts().map((l) => l.cle)).toEqual(["canevas:a", "projet:b"]);
    fermer();
    autre();
  });

  it("le projet ouvert se sait, d'où que cela vienne", () => {
    expect(projetOffert()).toBeUndefined();
    const projet = {} as NonNullable<ReturnType<typeof projetOffert>>;
    const autre = ecran({});
    const fermer = ecran({ projet });
    expect(projetOffert()).toBe(projet);
    fermer();
    autre();
  });
});
