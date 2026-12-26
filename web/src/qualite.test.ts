import { describe, expect, it } from "vitest";

import { BARRES_MAX, type Bug, GENRES, type Mesure, barres, chiffres, direMesure, estQualite, parGenre, plusLong } from "./qualite";

const mesure = (m: Partial<Mesure> = {}): Mesure => ({
  quand: "2026-12-26T00:00:00Z",
  version: "v",
  etat: "reussis",
  duree: 12,
  tests: 3,
  creux: 1,
  instable: false,
  defauts: 0,
  survivants: 0,
  ...m,
});
const bug = (b: Partial<Bug> = {}): Bug => ({ id: "b", quand: "", resume: "x", genre: "inconnu", test: "", ...b });

describe("la qualité des tests", () => {
  it("se montre dans sa carte", () => {
    expect([{ manifeste: { qualite: true } }, { manifeste: { qualite: "oui" } }, { manifeste: null }, {}].map(estQualite)).toEqual([
      true,
      false,
      false,
      false,
    ]);
    expect(GENRES).toMatchSnapshot();
  });

  it("dit chaque passage", () => {
    expect(direMesure(mesure())).toBe("Réussis en 12 s");
    expect(direMesure(mesure({ duree: 1 }))).toBe("Réussis en 1 s");
    expect(direMesure(mesure({ etat: "echoues", duree: 0.9, instable: true }))).toBe(
      "Échoués en moins d'une seconde, autre résultat sur le même code",
    );
  });

  it("se résume en cinq chiffres", () => {
    const vus = (q: Parameters<typeof chiffres>[0]) => chiffres(q).map((c) => [c.nom, c.valeur, c.detail]);
    expect(vus({ mesures: [], bugs: [] })).toEqual([
      ["Tests", "?", "jamais lancés"],
      ["Semblent creux", "?", "ne vérifient rien"],
      ["Défauts attrapés", "?", "pas encore essayé"],
      ["Résultats instables", "0", "sur 0 passage"],
      ["Bugs échappés", "0", "aucun signalé"],
    ]);
    const mesures = [mesure({ instable: true }), mesure({ defauts: 5, survivants: 2 }), ...Array.from({ length: BARRES_MAX - 2 }, () => mesure()), mesure({ instable: true, tests: 5, creux: 2 })];
    expect(vus({ mesures, bugs: [bug(), bug({ test: "t" })] })).toEqual([
      ["Tests", "5", "Réussis en 12 s, autre résultat sur le même code"],
      ["Semblent creux", "2", "ne vérifient rien"],
      ["Défauts attrapés", "3 sur 5", "glissés dans le code changé"],
      ["Résultats instables", "1", "sur 40 passages"],
      ["Bugs échappés", "2", "dont 1 sans test"],
    ]);
    expect(vus({ mesures: [mesure()], bugs: [] })[3][2]).toBe("sur 1 passage");
    expect(vus({ mesures: [], bugs: [bug({ test: "t" })] })[4]).toEqual(["Bugs échappés", "1", "attrapés par un test depuis"]);
  });

  it("montre les durées en barres", () => {
    const l = barres({ mesures: [mesure({ duree: 10 }), mesure({ duree: 5 }), mesure({ duree: 0.01 })], bugs: [] });
    expect(l.map((b) => b.hauteur)).toEqual([100, 50, 4]);
    expect(l[1].mesure.duree).toBe(5);
    expect(barres({ mesures: [mesure({ duree: 0 })], bugs: [] })[0].hauteur).toBe(4);
    expect(barres({ mesures: Array.from({ length: 50 }, (_, i) => mesure({ duree: i })), bugs: [] })[0].mesure.duree).toBe(10);
  });

  it("dit le plus long passage, l'échelle des barres", () => {
    expect(plusLong({ mesures: [mesure({ duree: 5 }), mesure({ duree: 90 }), mesure({ duree: 8 })], bugs: [] })).toBe("1 min 30 s");
    const vieille = [mesure({ duree: 90 }), ...Array.from({ length: BARRES_MAX }, () => mesure())];
    expect(plusLong({ mesures: vieille, bugs: [] })).toBe("12 s");
    expect(plusLong({ mesures: [mesure({ duree: 0.2 })], bugs: [] })).toBe("moins d'une seconde");
  });

  it("dit quels tests ont manqué, du plus fréquent au moins fréquent", () => {
    const bugs = [bug({ genre: "image" }), bug({ genre: "limites" }), bug({ genre: "limites" })];
    expect(parGenre({ mesures: [], bugs })).toEqual([
      { genre: "limites", nombre: 2 },
      { genre: "image", nombre: 1 },
    ]);
  });
});
