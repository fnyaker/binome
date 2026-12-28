import { beforeEach, describe, expect, it } from "vitest";

import { ABSENCES, APPAREIL_DEFAUT, MOLETTES, TAILLES_TEXTE, VUES, appliquerTexte, ecrireAppareil, lireAppareil } from "./appareil";

beforeEach(() => {
  localStorage.clear();
  document.documentElement.removeAttribute("style");
});

describe("les réglages de cet appareil", () => {
  it("sans rien d'enregistré : texte normal, le fil d'abord", () => {
    expect(lireAppareil()).toEqual({ texte: "normale", vue: "fil", molette: "auto", absence: "30" });
    expect(APPAREIL_DEFAUT).toEqual({ texte: "normale", vue: "fil", molette: "auto", absence: "30" });
  });

  it("propose quatre tailles de texte et trois vues", () => {
    expect(TAILLES_TEXTE.map((t) => [t.valeur, t.libelle, t.echelle])).toEqual([
      ["petite", "Petite", 0.9],
      ["normale", "Normale", 1],
      ["grande", "Grande", 1.15],
      ["tres-grande", "Très grande", 1.3],
    ]);
    expect(VUES.map((v) => [v.valeur, v.libelle])).toEqual([
      ["fil", "Fil"],
      ["cartes", "Cartes"],
      ["canevas", "Canevas"],
    ]);
  });

  it("résume une absence de 30 minutes, ou de la durée choisie", () => {
    expect(ecrireAppareil({ absence: "120" }).absence).toBe("120");
    expect(lireAppareil().absence).toBe("120");
    localStorage.setItem("binome.appareil", '{"absence":"7"}');
    expect(lireAppareil().absence).toBe("30");
    // La valeur enregistrée est la durée, en minutes.
    for (const a of ABSENCES) expect(a.minutes).toBe(Number(a.valeur) || 0);
  });

  it("propose après quelle absence résumer", () => {
    expect(ABSENCES.map((a) => [a.valeur, a.libelle])).toEqual([
      ["jamais", "Jamais"],
      ["10", "Après 10 minutes"],
      ["30", "Après 30 minutes"],
      ["120", "Après 2 heures"],
      ["480", "Après 8 heures"],
    ]);
  });

  it("laisse deviner la molette, ou la fixer", () => {
    expect(MOLETTES.map((m) => [m.valeur, m.libelle])).toEqual([
      ["auto", "Deviner"],
      ["touchpad", "Le défilement déplace"],
      ["souris", "Le défilement zoome"],
    ]);
    expect(ecrireAppareil({ molette: "souris" }).molette).toBe("souris");
    expect(lireAppareil().molette).toBe("souris");
  });

  it("garde chaque choix dans ce navigateur, sans toucher aux autres", () => {
    expect(ecrireAppareil({ texte: "grande" })).toEqual({ texte: "grande", vue: "fil", molette: "auto", absence: "30" });
    expect(ecrireAppareil({ vue: "cartes" })).toEqual({ texte: "grande", vue: "cartes", molette: "auto", absence: "30" });
    expect(lireAppareil()).toEqual({ texte: "grande", vue: "cartes", molette: "auto", absence: "30" });
    expect(JSON.parse(localStorage.getItem("binome.appareil")!)).toEqual({ texte: "grande", vue: "cartes", molette: "auto", absence: "30" });
  });

  it.each(["pas du JSON", "null", "3", '{"texte":"enorme","vue":7}'])("ignore une valeur abîmée : %s", (brut) => {
    localStorage.setItem("binome.appareil", brut);
    expect(lireAppareil()).toEqual(APPAREIL_DEFAUT);
  });

  it("garde la partie valable d'une valeur à moitié abîmée", () => {
    localStorage.setItem("binome.appareil", '{"texte":"petite","vue":"autre"}');
    expect(lireAppareil()).toEqual({ texte: "petite", vue: "fil", molette: "auto", absence: "30" });
  });

  it("pose l'échelle du texte sur la racine, et rien pour la taille normale", () => {
    const racine = document.documentElement;
    appliquerTexte("grande");
    expect(racine.style.getPropertyValue("--echelle-texte")).toBe("1.15");
    appliquerTexte("normale");
    expect(racine.style.getPropertyValue("--echelle-texte")).toBe("");
  });
});
