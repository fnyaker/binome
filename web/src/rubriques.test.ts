// @vitest-environment node
import { describe, expect, it } from "vitest";

import { REGLAGES } from "./heritage";
import { type Rubrique, RUBRIQUES_PROJET, chercher, rubriquesApplication, voisine } from "./rubriques";

const essai: Rubrique[] = [
  { id: "general", nom: "Général", icone: "reglages", reglages: [{ nom: "Thème", mots: "sombre clair" }, { nom: "Ton nom" }] },
  { id: "reseau", nom: "Réseau", icone: "reseau", reglages: [{ nom: "Domaines autorisés" }, { nom: "Mode", mots: "réseau domaines" }] },
];
const noms = (q: string) => chercher(essai, q).map((t) => [t.rubrique.id, t.reglage]);

describe("recherche d'un réglage", () => {
  it("trouve un réglage du projet avec les mots de l'application", () => {
    expect(chercher(RUBRIQUES_PROJET, "pyright").map((t) => t.reglage)).toEqual(["Diagnostics du code"]);
    expect(chercher(RUBRIQUES_PROJET, "bash").map((t) => t.reglage)).toEqual(["Terminal sur le PC, hors conteneur"]);
  });

  it("trouve ce qui règle les fils d'un agent dans sa fiche", () => {
    for (const q of ["instances", "effort permis", "imposer"]) expect(chercher(RUBRIQUES_PROJET, q).map((t) => t.reglage), q).toEqual(["Agents du projet"]);
    expect(chercher(RUBRIQUES_PROJET, "sous-agent")).toEqual([]);
    expect(chercher(rubriquesApplication(true), "sous-agent")).toEqual([]);
  });

  it("trouve un libellé sans égard aux accents, à la casse ni à l'ordre des mots", () => {
    expect(noms("theme")).toEqual([["general", "Thème"]]);
    expect(noms("  AUTORISES dom ")).toEqual([["reseau", "Domaines autorisés"]]);
  });

  it("trouve aussi par un mot-clé, après les libellés, et par le nom de la rubrique, en tête", () => {
    expect(noms("sombre")).toEqual([["general", "Thème"]]);
    expect(noms("domaines")).toEqual([["reseau", "Domaines autorisés"], ["reseau", "Mode"]]);
    expect(noms("reseau")).toEqual([["reseau", null], ["reseau", "Mode"]]);
    // « m » : les libellés d'abord, dans l'ordre des rubriques, puis les mots-clés.
    expect(noms("m")).toEqual([["general", "Thème"], ["general", "Ton nom"], ["reseau", "Domaines autorisés"], ["reseau", "Mode"]]);
    expect(noms("c")).toEqual([["general", "Thème"]]);
    expect(noms("ral")).toEqual([]);
    expect(noms("s")).not.toContainEqual(["general", "Ton nom"]);
    expect(chercher(RUBRIQUES_PROJET, "apparence  et").map((t) => t.rubrique.id)).toEqual(["apparence"]);
  });

  it("ne rend rien d'une saisie vide ou sans correspondance", () => {
    expect(noms("   ")).toEqual([]);
    expect(noms("thème réseau")).toEqual([]);
  });
});

describe("flèches de la liste", () => {
  const ids = ["a", "b", "c"];
  it("va à la voisine, en boucle, et aux deux bouts", () => {
    expect(voisine(ids, "a", "ArrowDown")).toBe("b");
    expect(voisine(ids, "c", "ArrowDown")).toBe("a");
    expect(voisine(ids, "a", "ArrowUp")).toBe("c");
    expect(voisine(ids, "c", "ArrowUp")).toBe("b");
    expect(voisine(ids, "b", "Home")).toBe("a");
    expect(voisine(ids, "b", "End")).toBe("c");
    expect(voisine(ids, "b", "Enter")).toBeNull();
  });
});

describe("rubriques des deux fenêtres", () => {
  const fenetres: [string, Rubrique[]][] = [
    ["application, au propriétaire", rubriquesApplication(true)],
    ["application, à un invité", rubriquesApplication(false)],
    ["projet", RUBRIQUES_PROJET],
  ];
  it.each(fenetres)("%s : ids, icônes et réglages sans doublon", (_, rubriques) => {
    const unique = (l: string[]) => expect(new Set(l).size).toBe(l.length);
    unique(rubriques.map((r) => r.id));
    unique(rubriques.map((r) => r.icone));
    for (const r of rubriques) {
      expect(r.reglages.length, r.nom).toBeGreaterThan(0);
      unique(r.reglages.map((x) => x.nom));
    }
  });

  // Le plan complet : un réglage déplacé, renommé ou oublié se voit à la relecture.
  it.each(fenetres)("%s : le plan", (_, rubriques) => {
    const lignes = rubriques.flatMap((r) => [`${r.nom} [${r.id}, ${r.icone}]`, ...r.reglages.map((x) => `  ${x.nom} | ${x.mots ?? ""}`)]);
    expect(lignes.join("\n")).toMatchSnapshot();
  });

  it("l'accès du téléphone ne se montre qu'au propriétaire", () => {
    const acces = (proprietaire: boolean) => chercher(rubriquesApplication(proprietaire), "téléphone").map((t) => t.reglage);
    expect(acces(true)).toContain("Accès depuis un téléphone");
    expect(acces(false)).not.toContain("Accès depuis un téléphone");
  });

  it("les machines reliées aussi", () => {
    const ids = (proprietaire: boolean) => rubriquesApplication(proprietaire).map((r) => r.id);
    expect(ids(true)).toEqual(expect.arrayContaining(["machines", "services"]));
    expect(ids(false)).toEqual(ids(true).filter((id) => id !== "machines" && id !== "services"));
  });

  it("la rubrique Comportement connaît chaque réglage hérité", () => {
    const comportement = RUBRIQUES_PROJET.find((r) => r.id === "comportement")!;
    expect(comportement.reglages.map((r) => r.nom).sort()).toEqual([...REGLAGES.map((r) => r.libelle), "Accords retenus"].sort());
  });
});
