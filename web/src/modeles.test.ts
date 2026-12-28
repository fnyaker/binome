import { describe, expect, it } from "vitest";

import type { ModeleInfo, Parametre } from "./api";
import { aToi, chercherModeles, deplacer, iconeModele, ligneNeuve, marqueModele, modeleDe, montre, nomPlugin, parNiveau, valeurDe } from "./modeles";
import type { LienModele } from "./schema";

const modele = (niveau: ModeleInfo["niveau"], id: string, version = 1): ModeleInfo => ({
  niveau,
  id,
  version,
  nom: id,
  description: "",
  parametres: [],
  canevas: false,
  largeur: 1,
  hauteur: 1,
});
const lien = (l: Partial<LienModele>): LienModele => ({ id: "k", version: 1, niveau: "livre", empreinte: "e", ...l });
const p = (sorte: Parametre["sorte"], plus: Partial<Parametre> = {}): Parametre => ({ nom: "x", libelle: "X", sorte, ...plus });

describe("modèles de cartes", () => {
  it("range par niveau, le projet d'abord", () => {
    const [a, b, c] = [modele("livre", "a"), modele("projet", "b"), modele("livre", "c")];
    expect(parNiveau([a, b, c])).toEqual([
      { titre: "De ce projet", modeles: [b] },
      { titre: "Livrés avec Binome", modeles: [a, c] },
    ]);
    expect(parNiveau([modele("commun", "d")])[0].titre).toBe("Communs à tous les projets");
  });

  it("range chaque plugin sous son nom, avant les livrés", () => {
    const [livre, z, a, a2, commun] = [modele("livre", "k"), modele("plugin", "zoo:k"), modele("plugin", "a.b:k"), modele("plugin", "a.b:l"), modele("commun", "k")];
    expect(parNiveau([livre, z, a, a2, commun])).toEqual([
      { titre: "Communs à tous les projets", modeles: [commun] },
      { titre: "Plugin a.b", modeles: [a, a2] },
      { titre: "Plugin zoo", modeles: [z] },
      { titre: "Livrés avec Binome", modeles: [livre] },
    ]);
    expect(nomPlugin("meteo:carte")).toBe("meteo");
  });

  it("seuls les modèles gardés ici s'effacent et se partagent", () => {
    expect((["projet", "commun", "livre", "plugin"] as const).filter((niveau) => aToi({ niveau }))).toEqual(["projet", "commun"]);
  });

  it("retrouve le modèle d'une carte à son niveau", () => {
    const liste = [modele("projet", "k", 3), modele("livre", "z"), modele("livre", "k", 2)];
    expect(modeleDe(lien({}), liste)).toBe(liste[2]);
    expect(modeleDe(lien({ niveau: "commun" }), liste)).toBeUndefined();
    expect(modeleDe(undefined, liste)).toBeUndefined();
  });

  it("signale une carte modifiée ou en retard d'une version", () => {
    const liste = [modele("livre", "k", 2)];
    expect(marqueModele(undefined, liste)).toBe("");
    expect(marqueModele(lien({ version: 2 }), liste)).toBe("");
    expect(marqueModele(lien({ version: 3 }), liste)).toBe("");
    expect(marqueModele(lien({}), [])).toBe("");
    expect(marqueModele(lien({}), liste)).toBe("Version 2 disponible");
    expect(marqueModele(lien({ version: 2, modifiee: true }), liste)).toBe("Modifiée");
    expect(marqueModele(lien({ modifiee: true }), liste)).toBe("Modifiée · Version 2 disponible");
  });

  it("donne à chaque paramètre sa valeur, sinon son défaut", () => {
    expect(valeurDe(p("texte"), { x: "a" })).toBe("a");
    expect(valeurDe(p("case", { defaut: true }), { x: false })).toBe(false);
    expect(valeurDe(p("texte", { defaut: "d" }), {})).toBe("d");
    expect(valeurDe(p("texte"), {})).toBe("");
    expect(valeurDe(p("agent"), {})).toBe("");
    expect(valeurDe(p("nombre"), {})).toBe(0);
    expect(valeurDe(p("case"), {})).toBe(false);
    expect(valeurDe(p("liste"), {})).toEqual([]);
    expect(valeurDe(p("choix", { choix: [{ valeur: "a", libelle: "A" }] }), {})).toBe("a");
    expect(valeurDe(p("choix"), {})).toBe("");
    expect(valeurDe(p("choix", { choix: [] }), {})).toBe("");
    expect(ligneNeuve([p("nombre"), p("texte", { nom: "n", defaut: "N" })])).toEqual({ x: 0, n: "N" });
  });

  it("ne montre un champ que si l'autre a la valeur voulue", () => {
    const regle = p("choix", { nom: "regle", choix: [{ valeur: "rien", libelle: "" }] });
    const role = p("role", { nom: "role", si: "regle=file" });
    const champs = [regle, role];
    expect(montre(regle, champs, {})).toBe(true);
    expect(montre(role, champs, { regle: "file" })).toBe(true);
    expect(montre(role, champs, { regle: "agent" })).toBe(false);
    expect(montre(role, champs, {}), "le défaut compte").toBe(false);
    expect(montre(role, [role], { regle: "file" })).toBe(false);
    expect(montre(role, [role, regle], { role: "file" }), "l'autre champ, où qu'il soit").toBe(false);
    expect(montre(role, [role, regle], { regle: "file" })).toBe(true);
  });

  it("déplace une ligne d'un cran, sans sortir de la liste", () => {
    const l = ["a", "b", "c"];
    expect(deplacer(l, 0, 1)).toEqual(["b", "a", "c"]);
    expect(deplacer(l, 2, -1)).toEqual(["a", "c", "b"]);
    expect(deplacer(l, 1, -1)).toEqual(["b", "a", "c"]);
    expect(deplacer(l, 0, -1)).toBe(l);
    expect(deplacer(l, 2, 1)).toBe(l);
    expect(l).toEqual(["a", "b", "c"]);
  });
});

describe("l'icône d'un modèle", () => {
  it("est la sienne s'il est livré, sinon celle de sa sorte", () => {
    const m = (id: string, niveau: "livre" | "projet", canevas = false) => iconeModele({ id, niveau, canevas });
    expect(["kanban", "tableau", "idees", "croquis", "apercu", "code", "flux", "fichier", "image", "connaissances", "methodes", "recherche"].map((id) => m(id, "livre"))).toEqual(["colonnes", "tableau", "idee", "crayon", "ecran", "code", "flux", "document", "image", "livre", "journal", "recherche"]);
    expect(["graphique", "diagramme", "vue-2d", "vue-3d", "electronique", "navigateur"].map((id) => m(id, "livre"))).toEqual([
      "courbe",
      "arbre",
      "plan",
      "cube",
      "circuit",
      "reseau",
    ]);
    expect(["quiz", "predictions", "debat"].map((id) => m(id, "livre"))).toEqual(["livre", "courbe", "bifurcation"]);
    expect(m("appareil-electronique", "livre", true)).toBe("sousCanevas");
    // Un modèle du projet peut porter le même id : il n'est pas celui de Binome.
    expect(m("kanban", "projet")).toBe("carte");
    expect(m("autre", "projet", true)).toBe("sousCanevas");
  });
});

describe("chercher un modèle", () => {
  const m = (nom: string, description: string) => ({ nom, description }) as ModeleInfo;
  const l = [m("Tableau", "Une table éditable"), m("Kanban", "Des tâches à déplacer dans un tableau"), m("Idées", "À trier")];
  const noms = (saisie: string) => chercherModeles(l, saisie).map((x) => x.nom);

  it("rien de tapé : tous, dans leur ordre", () => {
    expect(noms("")).toEqual(["Tableau", "Kanban", "Idées"]);
    expect(noms("  ")).toEqual(["Tableau", "Kanban", "Idées"]);
  });
  it("chaque mot compte, sans accent ni casse", () => {
    expect(noms("idees")).toEqual(["Idées"]);
    expect(noms("TACHES deplacer")).toEqual(["Kanban"]);
    expect(noms("taches trier")).toEqual([]);
  });
  it("ceux dont le nom répond passent devant", () => {
    expect(chercherModeles([l[1], l[0]], "tableau").map((x) => x.nom)).toEqual(["Tableau", "Kanban"]);
  });
});
