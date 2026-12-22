import { beforeEach, describe, expect, it } from "vitest";

import { APPAREIL_DEFAUT, TAILLES_TEXTE, VUES, appliquerTexte, ecrireAppareil, lireAppareil } from "./appareil";

beforeEach(() => {
  localStorage.clear();
  document.documentElement.removeAttribute("style");
});

describe("les réglages de cet appareil", () => {
  it("sans rien d'enregistré : texte normal, le fil d'abord", () => {
    expect(lireAppareil()).toEqual({ texte: "normale", vue: "fil" });
    expect(APPAREIL_DEFAUT).toEqual({ texte: "normale", vue: "fil" });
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

  it("garde chaque choix dans ce navigateur, sans toucher aux autres", () => {
    expect(ecrireAppareil({ texte: "grande" })).toEqual({ texte: "grande", vue: "fil" });
    expect(ecrireAppareil({ vue: "cartes" })).toEqual({ texte: "grande", vue: "cartes" });
    expect(lireAppareil()).toEqual({ texte: "grande", vue: "cartes" });
    expect(JSON.parse(localStorage.getItem("binome.appareil")!)).toEqual({ texte: "grande", vue: "cartes" });
  });

  it.each(["pas du JSON", "null", "3", '{"texte":"enorme","vue":7}'])("ignore une valeur abîmée : %s", (brut) => {
    localStorage.setItem("binome.appareil", brut);
    expect(lireAppareil()).toEqual(APPAREIL_DEFAUT);
  });

  it("garde la partie valable d'une valeur à moitié abîmée", () => {
    localStorage.setItem("binome.appareil", '{"texte":"petite","vue":"autre"}');
    expect(lireAppareil()).toEqual({ texte: "petite", vue: "fil" });
  });

  it("pose l'échelle du texte sur la racine, et rien pour la taille normale", () => {
    const racine = document.documentElement;
    appliquerTexte("grande");
    expect(racine.style.getPropertyValue("--echelle-texte")).toBe("1.15");
    appliquerTexte("normale");
    expect(racine.style.getPropertyValue("--echelle-texte")).toBe("");
  });
});
