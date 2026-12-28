import { describe, expect, it } from "vitest";

import type { Secours } from "./api";
import type { Copie } from "./copies";
import type { Somme } from "./equipe";
import { type Coureur, type Tournoi, ETATS, JUGE_LIVRE, aRanger, distinctions, empechement, estTournoi, preparationDe, sansCoureur, tournoiDe } from "./tournoi";

const s = (harness: string, model: string | null = null): Secours => ({ harness, model, effort: null });
const somme = (x: Partial<Somme> = {}): Somme => ({ tours: 1, entree: 0, sortie: 0, cache: 0, estimes: 0, cout: 0, sansCout: 0, dureeMs: 0, ...x });
const coureur = (id: string, x: Partial<Coureur> = {}): Coureur => ({
  ...s("h"),
  id,
  nom: id,
  etat: "fini",
  dit: "",
  message: null,
  dureeMs: 1000,
  somme: somme(),
  ...x,
});
const tournoi = (x: Partial<Tournoi> = {}): Tournoi => ({
  etat: "fini",
  consigne: "Corrige",
  coureurs: [coureur("a", { ...s("h", "m"), effort: "high" }), coureur("b")],
  juge: "Juge",
  seul: true,
  avis: null,
  choisi: null,
  ...x,
});

describe("la carte Tournoi", () => {
  it("se reconnaît à son manifeste et garde son tournoi", () => {
    expect(estTournoi({ manifeste: { tournoi: true } })).toBe(true);
    expect(estTournoi({ manifeste: { equipe: true } })).toBe(false);
    expect(estTournoi({})).toBe(false);
    const t = tournoi();
    expect(tournoiDe({ etat: { tournoi: t } })).toBe(t);
    expect(tournoiDe({ etat: {} })).toBeNull();
    expect(tournoiDe(undefined)).toBeNull();
  });

  it("propose ce qu'on préparait, sinon le dernier tournoi, sinon le défaut", () => {
    const defaut = [s("x"), s("y")];
    expect(preparationDe({}, defaut)).toEqual({ consigne: "", coureurs: defaut, juge: "", seul: false });
    expect(preparationDe({ etat: { tournoi: tournoi() } }, defaut)).toEqual({
      consigne: "Corrige",
      coureurs: [{ ...s("h", "m"), effort: "high" }, s("h")],
      juge: "Juge",
      seul: true,
    });
    const preparation = { consigne: "Autre", coureurs: [s("z")] };
    expect(preparationDe({ etat: { tournoi: tournoi(), preparation } }, defaut)).toEqual({ ...preparation, juge: "", seul: false });
  });

  it("dit pourquoi il ne peut pas partir", () => {
    const p = (consigne: string, n: number) => empechement({ consigne, coureurs: Array(n).fill(s("h")), juge: "", seul: false });
    expect(p(" ", 2)).toBe("Écris d'abord la tâche.");
    expect(p("x", 1)).toBe("Il faut au moins deux modèles.");
    expect([p("x", 2), p("x", 6)]).toEqual([null, null]);
    expect(p("x", 7)).toBe("6 modèles au plus.");
    expect(sansCoureur([s("a"), s("b"), s("c")], 1)).toEqual([s("a"), s("c")]);
    expect(sansCoureur([s("a"), s("b")], 1)).toHaveLength(2);
  });

  it("dit qui est en tête, seulement quand cela se compare", () => {
    const dit = (...l: Coureur[]) => Object.fromEntries(distinctions(l));
    const vite = coureur("a", { dureeMs: 10_000, somme: somme({ cout: 9 }) });
    const lent = coureur("b", { dureeMs: 20_000, somme: somme({ cout: 3 }) });
    expect(dit(vite, lent)).toEqual({ a: ["le plus rapide"], b: ["le moins cher"] });
    expect(dit(vite, { ...lent, dureeMs: 10_400 })).toEqual({ b: ["le moins cher"] });
    expect(dit(vite, { ...lent, etat: "echec" })).toEqual({});
    const connu = { ...lent, dureeMs: 10_000 };
    expect(dit(vite, { ...connu, somme: somme({ cout: 3, sansCout: 1 }) })).toEqual({});
    expect(dit(vite, { ...connu, somme: somme({ tours: 0 }) })).toEqual({});
    // Un coût inconnu ne se compare pas : les jetons, s'ils sont comptés.
    const sans = (id: string, sortie: number, estimes = 0) => coureur(id, { somme: somme({ sansCout: 1, sortie, estimes }) });
    expect(dit(sans("a", 5), sans("b", 9))).toEqual({ a: ["le moins de jetons"] });
    expect(dit(sans("a", 5), sans("b", 9, 1))).toEqual({});
  });

  it("range les copies des autres", () => {
    const copies = ["a", "b", "z"].map((id) => ({ id }) as Copie);
    expect(aRanger(tournoi({ choisi: "a" }), copies)).toEqual(["b"]);
    expect(aRanger(tournoi(), copies)).toEqual(["a", "b"]);
    // La copie d'un coureur dans son fil ne porte pas l'id de l'agent.
    const ailleurs = tournoi({ choisi: "a", coureurs: [coureur("a", { copie: "a@c" }), coureur("b", { copie: "b@c" })] });
    expect(aRanger(ailleurs, [{ id: "a@c" }, { id: "b@c" }] as Copie[])).toEqual(["b@c"]);
  });
});

it("les mots de la carte, et le juge que livre le moteur", () => {
  expect(ETATS).toEqual({ court: "Au travail", fini: "Fini", echec: "En échec", arrete: "Arrêté" });
  expect(JUGE_LIVRE).toBe("livre:departager");
});
