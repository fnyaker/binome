// Le journal technique (docs/entretien.md § 3), côté interface.

import { describe, expect, it } from "vitest";

import { FILTRES, lignesMontrees, niveau, nomExport } from "./journalTechnique";

const INFO = "2026-12-27T10:00:00.1Z  INFO binome: projets dans ~/Binome";
const WARN = "2026-12-27T10:00:01.1Z  WARN binome: secrets illisibles";
const ERROR = "2026-12-27T10:00:02.1Z ERROR binome: le moteur a buté :";

describe("le journal technique", () => {
  it("lit le niveau d'une ligne, pas un mot de son texte", () => {
    expect([INFO, WARN, ERROR].map(niveau)).toEqual([null, "avertissement", "erreur"]);
    expect(niveau("2026-12-27T10:00:00Z INFO x: un WARN dedans")).toBeNull();
    expect(niveau("WARN sans date")).toBeNull();
  });

  it("garde la suite d'une erreur avec elle", () => {
    const lignes = [INFO, "suite d'info", ERROR, "à la ligne 12", INFO, WARN];
    expect(lignesMontrees(lignes, "tout").map((l) => l.texte)).toEqual(lignes);
    expect(lignesMontrees(lignes, "problemes")).toEqual([
      { texte: ERROR, niveau: "erreur" },
      { texte: "à la ligne 12", niveau: "erreur" },
      { texte: WARN, niveau: "avertissement" },
    ]);
  });

  it("une date au milieu d'une ligne n'en commence pas une autre", () => {
    const suite = "  depuis le 2026-12-27T09:00:00Z";
    expect(lignesMontrees([ERROR, suite], "problemes").map((l) => l.texte)).toEqual([ERROR, suite]);
  });

  it("propose de tout voir, ou les problèmes seuls", () => {
    expect(FILTRES).toEqual([
      { valeur: "tout", libelle: "Tout" },
      { valeur: "problemes", libelle: "Avertissements et erreurs" },
    ]);
  });

  it("nomme l'export par son jour", () => {
    expect(nomExport(new Date("2026-12-27T10:00:00Z"))).toBe("binome-journal-2026-12-27.txt");
  });
});
