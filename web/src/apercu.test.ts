import { describe, expect, it } from "vitest";

import { type Execution, TAILLES, type TableauRecettes, adresseDe, apercuDe, cadrer, dire, enCours, relecture } from "./apercu";

const execution = (e: Partial<Execution>): Execution => ({
  id: "1",
  recette: "montrer",
  commande: "npm run dev",
  serveur: true,
  agent: null,
  etat: "prete",
  code: null,
  duree: 1,
  resume: null,
  montree: null,
  ...e,
});

describe("la carte Aperçu", () => {
  it("se reconnaît à son manifeste", () => {
    expect(apercuDe({ manifeste: { apercu: "montrer" } })).toBe("montrer");
    for (const manifeste of [undefined, null, "x", {}, { apercu: 3 }, { apercu: "" }]) {
      expect(apercuDe({ manifeste })).toBeNull();
    }
  });

  it("montre la page entière dans la place qu'elle a", () => {
    expect(TAILLES.map((t) => t.id)).toEqual(["pc", "tablette", "telephone"]);
    // Le téléphone tient en hauteur : c'est elle qui décide.
    expect(cadrer("telephone", 800, 422)).toEqual({ largeur: 390, hauteur: 844, echelle: 0.5 });
    expect(cadrer("tablette", 410, 4000)).toEqual({ largeur: 820, hauteur: 1180, echelle: 0.5 });
    // Jamais agrandie.
    expect(cadrer("telephone", 2000, 2000).echelle).toBe(1);
    // L'ordinateur remplit la carte : au moins 1280 de large, réduit au besoin.
    expect(cadrer("pc", 640, 400)).toEqual({ largeur: 1280, hauteur: 800, echelle: 0.5 });
    expect(cadrer("pc", 1600, 900)).toEqual({ largeur: 1600, hauteur: 900, echelle: 1 });
    // Pas encore mesurée.
    expect(cadrer("pc", 0, 0)).toEqual({ largeur: 1280, hauteur: 0, echelle: 1 });
    expect(cadrer("telephone", 0, 0).echelle).toBe(1);
  });

  it("dit l'état en mots", () => {
    expect(dire(undefined)).toBe("Pas lancée");
    const mots = (
      [
        ["preparation", "Se prépare"],
        ["en-cours", "Démarre"],
        ["prete", "En marche"],
        ["reussie", "Réussie"],
        ["echouee", "Échouée"],
        ["arretee", "Arrêtée"],
        ["trop-longue", "Trop longue"],
      ] as const
    ).map(([etat, mot]) => [dire(execution({ etat })), mot]);
    for (const [vu, attendu] of mots) expect(vu).toBe(attendu);
    expect(dire(execution({ etat: "en-cours", serveur: false }))).toBe("En cours");
  });

  it("sait ce qui tourne encore", () => {
    expect(enCours(undefined)).toBe(false);
    expect((["preparation", "en-cours", "prete"] as const).every((etat) => enCours(execution({ etat })))).toBe(true);
    expect((["reussie", "echouee", "arretee", "trop-longue"] as const).some((etat) => enCours(execution({ etat })))).toBe(false);
  });

  it("ne sert une adresse que si une version répond", () => {
    const adresses = { montrer: "http://apercu-a.localhost:7071/" };
    expect(adresseDe(adresses, execution({ montree: "1" }))).toBe(adresses.montrer);
    expect(adresseDe(adresses, execution({}))).toBeNull();
    expect(adresseDe(adresses, undefined)).toBeNull();
    expect(adresseDe({}, execution({ montree: "1" }))).toBeNull();
  });
});

describe("la relecture des recettes", () => {
  const tableau = (etat: Execution["etat"]): TableauRecettes => ({
    recettes: {},
    erreur: null,
    proposees: null,
    executions: [execution({ etat })],
    adresses: {},
  });
  it("rend ce que dit le moteur", async () => {
    const r = relecture(async () => tableau("prete"));
    r.recevoir([execution({ etat: "en-cours" })]);
    expect(await r.lire()).toEqual(tableau("prete"));
  });
  it("garde l'état annoncé pendant la lecture : la réponse est plus vieille", async () => {
    let repondre = (_: TableauRecettes) => {};
    const r = relecture(() => new Promise<TableauRecettes>((ok) => (repondre = ok)));
    const lu = r.lire();
    r.recevoir([execution({ etat: "prete" })]);
    r.recevoir([execution({ etat: "arretee" })]);
    repondre({ ...tableau("prete"), erreur: "x" });
    expect(await lu).toEqual({ ...tableau("arretee"), erreur: "x" });
  });
});
