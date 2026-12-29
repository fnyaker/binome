// Les données d'un graphique : lecture, types de colonnes, flux et axes.

import { describe, expect, it, vi } from "vitest";

import * as D from "./donnees";

const col = (nom: string, sorte: D.Sorte) => ({ nom, sorte });

describe("lireCsv", () => {
  it("prend le séparateur de la première ligne", () => {
    expect(D.lireCsv("a;b\n1,5;2")).toEqual({ lignes: [["a", "b"], ["1,5", "2"]], separateur: ";" });
    expect(D.lireCsv("a\tb,c\td").separateur).toBe("\t");
    expect(D.lireCsv("a,b;c\n1;2;3;4").separateur).toBe(",");
    expect(D.lireCsv("seule").separateur).toBe(",");
  });

  it("suit les guillemets, les sauts de ligne dans une cellule et le BOM", () => {
    expect(D.lireCsv('\ufeffnom,"dit ""oui"""\r\n"a,b","deux\nlignes"\r\n\r\n,\nx"y,2').lignes).toEqual([
      ["nom", 'dit "oui"'],
      ["a,b", "deux\nlignes"],
      ['x"y', "2"],
    ]);
    expect(D.lireCsv("a\ufeffb").lignes).toEqual([["a\ufeffb"]]);
  });

  it("garde les cellules vides d'une ligne qui n'est pas vide", () => {
    expect(D.lireCsv("a,b,c\n,2,\n").lignes).toEqual([["a", "b", "c"], ["", "2", ""]]);
  });
});

describe("nombre et date", () => {
  it("lit un nombre à la française ou à l'anglaise", () => {
    const cas: [unknown, number | null][] = [
      ["1.5", 1.5], ["1,5", 1.5], [" -3 ", -3], ["+2", 2], ["1e3", 1000], ["1E-2", 0.01], [".5", 0.5], ["4,", 4], [",25", 0.25], ["1e10", 1e10],
      ["12 500", 12500], ["1\u202f234\u00a0567,8", 1234567.8], [7, 7], [0, 0],
      ["1 2", null], ["12 5000", null], ["", null], ["1.2.3", null], ["12px", null], ["x1", null], ["-", null], ["1e", null],
      [Number.NaN, null], [Number.POSITIVE_INFINITY, null], [true, null], [null, null],
    ];
    for (const [v, attendu] of cas) expect(D.nombre(v), String(v)).toBe(attendu);
  });

  it("lit une date ISO ou jour/mois/année, à l'heure du lecteur", () => {
    const ici = (...a: number[]) => new Date(...(a as [number, number])).getTime();
    expect(D.date("2026-12-25")).toBe(ici(2026, 11, 25));
    expect(D.date("2026-12")).toBe(ici(2026, 11, 1));
    expect(D.date(" 2026-12-25 14:30 ")).toBe(ici(2026, 11, 25, 14, 30));
    expect(D.date("2026-12-25T14:30:05Z")).toBe(Date.UTC(2026, 11, 25, 14, 30, 5));
    expect(D.date("2026-12-25T14:30:05.250+01:00")).toBe(Date.UTC(2026, 11, 25, 13, 30, 5, 250));
    expect(D.date("25/12/2026")).toBe(ici(2026, 11, 25));
    expect(D.date("5/2/2026 8:05")).toBe(ici(2026, 1, 5, 8, 5));
    expect(D.date("05/02/2026 08:05:09")).toBe(ici(2026, 1, 5, 8, 5, 9));
    expect(D.date("2026-12-25T14:30+0100")).toBe(Date.UTC(2026, 11, 25, 13, 30));
    // Sans heure, JavaScript lirait un jour ISO à l'heure de Greenwich.
    const lire = vi.spyOn(Date, "parse");
    D.date("2026-12-25");
    D.date("2026-12");
    expect(lire.mock.calls).toEqual([["2026-12-25T00:00"], ["2026-12-01T00:00"]]);
    lire.mockRestore();
    for (const v of ["05/02/2026 30:00", "le 2026-12-25", "2026-12-25 (midi)", "31/02/2026", "12/25/2026", "2026", "2026-13-01", "2026-1-1", "x2026-12-25", "2026-12-25x", "le 25/12/2026", "25/12/2026 !", 20261225, null])
      expect(D.date(v), String(v)).toBeNull();
  });
});

describe("typer", () => {
  it("une colonne est de nombres ou de dates si toutes ses cellules remplies en sont", () => {
    const t = D.typer(["n", "d", "x", "vide", "mixte"], [
      ["1", "2026-01-01", "a", "", "1"],
      ["", null, 3, " ", "2026-01-01"],
      [2, "2026-01-02", { k: 1 }, undefined, null],
    ]);
    expect(t.colonnes.map((c) => c.sorte)).toEqual(["nombre", "date", "texte", "texte", "texte"]);
    expect(t.lignes).toEqual([
      [1, D.date("2026-01-01"), "a", null, "1"],
      [null, null, "3", null, "2026-01-01"],
      [2, D.date("2026-01-02"), '{"k":1}', null, null],
    ]);
  });
});

describe("deTexte", () => {
  it("un CSV avec ou sans noms de colonnes", () => {
    expect(D.deTexte("Mois;Ventes\njanv.;3\nfévr.;4,5\n")).toEqual({
      colonnes: [col("Mois", "texte"), col("Ventes", "nombre")],
      lignes: [["janv.", 3], ["févr.", 4.5]],
    });
    expect(D.deTexte("1,2\n3,4,5")).toEqual({
      colonnes: [col("Colonne 1", "nombre"), col("Colonne 2", "nombre"), col("Colonne 3", "nombre")],
      lignes: [[1, 2, null], [3, 4, 5]],
    });
    expect(D.deTexte("2026-01-01,a\n2026-01-02,b").colonnes[0]).toEqual(col("Colonne 1", "date"));
  });

  it("des noms vides ou répétés restent distincts", () => {
    expect(D.deTexte("a,, a,a\n1,2,3,4").colonnes.map((c) => c.nom)).toEqual(["a", "Colonne 2", "a (2)", "a (3)"]);
  });

  it("toutes les formes de JSON d'une table", () => {
    const attendue = { colonnes: [col("x", "texte"), col("y", "nombre")], lignes: [["a", 1], ["b", 2]] };
    for (const v of [
      [{ x: "a", y: 1 }, { x: "b", y: 2 }],
      [["x", "y"], ["a", 1], ["b", 2]],
      { colonnes: ["x", "y"], lignes: [{ y: 1, x: "a", z: 9 }, { x: "b", y: 2 }] },
      { colonnes: ["x", "y"], lignes: [["a", 1], ["b", 2]] },
      { lignes: [["x", "y"], ["a", 1], ["b", 2]] },
      { x: ["a", "b"], y: [1, 2] },
    ])
      expect(D.deTexte(` ${JSON.stringify(v)}`)).toEqual(attendue);
    expect(D.deTexte('{"lignes":[{"x":"a"},{"y":1}]}').lignes).toEqual([["a", null], [null, 1]]);
    expect(D.deTexte("[4, 5]")).toEqual({ colonnes: [col("Rang", "nombre"), col("Valeur", "nombre")], lignes: [[1, 4], [2, 5]] });
    expect(D.deTexte('{"a": 3, "b": "4,5"}')).toEqual({ colonnes: [col("Nom", "texte"), col("Valeur", "nombre")], lignes: [["a", 3], ["b", 4.5]] });
    expect(D.deTexte('{"lignes":[1,2]}')).toEqual({ colonnes: [col("lignes", "nombre")], lignes: [[1], [2]] });
    expect(D.deTexte('{"x":[1],"y":[2,3]}').lignes).toEqual([[1, 2], [null, 3]]);
  });

  it("dit ce qui ne va pas", () => {
    expect(() => D.deTexte(" \n")).toThrow("Il n'y a pas encore de données.");
    expect(() => D.deTexte("a,b\n")).toThrow("Il n'y a que les noms des colonnes : aucune ligne de données.");
    expect(() => D.deTexte("{oups")).toThrow(/^Ce JSON ne se lit pas : [^{]/);
    const pas = "Ce JSON n'est pas une table (attendu : une liste d'objets";
    for (const t of ["[]", "{}", '{"a":"b"}', '[1,{"a":1}]', "[1,[2]]", '[{"a":1},[2]]', '{"a":[1],"b":2}', '{"lignes":[{"a":1},[2]]}', '{"lignes":[[2],{"a":1}]}', '{"lignes":[1,{"a":1}]}', '{"lignes":[1,[2]]}'])
      expect(() => D.deTexte(t), t).toThrow(pas);
  });
});

describe("deBus et le flux", () => {
  it("reconnaît les types d'échange", () => {
    expect(D.deBus({ valeurs: { a: 1, b: "2,5", c: null }, t: 9 }, 5)).toEqual({ t: 9, valeurs: { a: 1, b: 2.5, c: null } });
    expect(D.deBus({ valeurs: { a: 1 } }, 5)).toEqual({ t: 5, valeurs: { a: 1 } });
    expect(D.deBus({ valeur: 3, nom: "Tension" }, 5)).toEqual({ t: 5, valeurs: { Tension: 3 } });
    expect(D.deBus({ valeur: "x", nom: "" }, 5)).toEqual({ t: 5, valeurs: { Valeur: null } });
    expect(D.deBus({ valeur: 1, nom: 4 }, 5)).toEqual({ t: 5, valeurs: { Valeur: 1 } });
    // Des mesures à plat, à côté de leur moment.
    expect(D.deBus({ t: 9, tension: 3.3, courant: 0.1 }, 5)).toEqual({ t: 9, valeurs: { tension: 3.3, courant: 0.1 } });
    for (const table of [{ t: 9 }, { tension: 3, courant: 1 }]) expect(D.estPoint(D.deBus(table, 5)), JSON.stringify(table)).toBe(false);
    expect(() => D.deBus({ t: 9, tension: 3, nom: "x" }, 5)).toThrow("n'est pas une table");
    expect(D.deBus({ lignes: [{ a: 1 }] }, 5)).toEqual({ colonnes: [col("a", "nombre")], lignes: [[1]] });
    expect(() => D.deBus(null, 5)).toThrow("n'est pas une table");
    expect(D.estPoint({ t: 1, valeurs: {} })).toBe(true);
    expect(D.estPoint(D.tableDeFlux())).toBe(false);
  });

  it("garde les derniers points et accueille une série qui arrive en route", () => {
    const t = D.tableDeFlux();
    D.ajouterPoint(t, { t: 1, valeurs: { a: 10 } }, 2);
    D.ajouterPoint(t, { t: 2, valeurs: { b: 5, a: 11 } }, 2);
    expect(t).toEqual({
      colonnes: [col("Temps", "date"), col("a", "nombre"), col("b", "nombre")],
      lignes: [[1, 10, null], [2, 11, 5]],
    });
    D.ajouterPoint(t, { t: 3, valeurs: { b: 6 } }, 2);
    expect(t.lignes).toEqual([[2, 11, 5], [3, null, 6]]);
    // Une série peut s'appeler comme l'axe.
    D.ajouterPoint(t, { t: 4, valeurs: { Temps: 1 } }, 2);
    expect(t.lignes[1]).toEqual([4, null, null, 1]);
  });
});

describe("choisir", () => {
  const t = D.typer(["Date", "a", "b", "note"], [["2026-01-01", 1, 2, "x"]]);

  it("prend la première colonne pour l'abscisse et les nombres qui restent", () => {
    expect(D.choisir(t, "", [])).toEqual({ abscisse: 0, series: [1, 2] });
    expect(D.choisir(t, " A ", [" "])).toEqual({ abscisse: 1, series: [2] });
    expect(D.choisir(t, "", ["B"])).toEqual({ abscisse: 0, series: [2] });
    const n = D.typer(["x", "y"], [[1, 2]]);
    expect(D.choisir(n, "", [])).toEqual({ abscisse: 0, series: [1] });
    expect(D.choisir(n, "  ", [])).toEqual({ abscisse: 0, series: [1] });
    expect(D.choisir(D.typer(["nom", "y"], [["a", 2]]), "", [])).toEqual({ abscisse: 0, series: [1] });
    // La première colonne demandée comme série : le rang sert d'abscisse.
    expect(D.choisir(n, "", ["x", "y"])).toEqual({ abscisse: -1, series: [0, 1] });
    expect(D.choisir(D.typer(["seule"], [[1]]), "", [])).toEqual({ abscisse: -1, series: [0] });
    expect(D.choisir(D.typer(["seule", "note"], [[1, "x"]]), "note", [])).toEqual({ abscisse: 1, series: [0] });
  });

  it("dit quelle colonne manque ou ne convient pas", () => {
    expect(() => D.choisir(t, " Temps ", [])).toThrow("La colonne « Temps » n'existe pas. Colonnes : Date, a, b, note.");
    expect(() => D.choisir(t, "", ["note"])).toThrow("La colonne « note » n'a pas que des nombres.");
    expect(() => D.choisir(D.typer(["a", "b"], [["x", "y"]]), "", [])).toThrow("Aucune colonne de nombres à montrer. Colonnes : a, b.");
  });

  it("choisit la forme d'après l'abscisse", () => {
    expect(D.formeAuto(t, { abscisse: 3, series: [1] })).toBe("barres");
    expect(D.formeAuto(t, { abscisse: 0, series: [1] })).toBe("courbe");
    expect(D.formeAuto(D.typer(["nom", "y"], [["a", 2]]), { abscisse: 0, series: [1] })).toBe("barres");
    expect(D.formeAuto(t, { abscisse: -1, series: [1] })).toBe("courbe");
  });
});

describe("les axes et les nombres", () => {
  const ici = (...a: number[]) => new Date(...(a as [number, number])).getTime();

  it("gradue les dates à des moments ronds", () => {
    expect(D.graduations(ici(2026, 0, 1, 10, 0, 3), ici(2026, 0, 1, 10, 0, 21), 5)).toEqual(
      [5, 10, 15, 20].map((s) => ici(2026, 0, 1, 10, 0, s)),
    );
    expect(D.graduations(ici(2026, 0, 1), ici(2026, 0, 2), 5)).toEqual([0, 6, 12, 18, 24].map((h) => ici(2026, 0, 1, h)));
    expect(D.graduations(ici(2026, 0, 15), ici(2026, 3, 10), 5)).toEqual([1, 2, 3].map((m) => ici(2026, m, 1)));
    expect(D.graduations(ici(2026, 0, 1), ici(2026, 2, 1), 5)).toEqual([0, 1, 2].map((m) => ici(2026, m, 1)));
    expect(D.graduations(ici(2019, 5, 1), ici(2026, 5, 1), 5)).toEqual([2020, 2022, 2024, 2026].map((a) => ici(a, 0, 1)));
    expect(D.graduations(ici(1000, 0, 1), ici(2026, 0, 1), 5)).toEqual([1000, 1100, 1200, 1300, 1400, 1500, 1600, 1700, 1800, 1900, 2000].map((a) => ici(a, 0, 1)));
    expect(D.graduations(5, 5, 4)).toEqual([]);
    // Le pas laisse moins de graduations que la place : pas autant.
    expect(D.graduations(0, 5000, 5)).toEqual([0, 2000, 4000]);
    const debut = ici(2026, 0, 1);
    expect(D.graduations(debut, debut + 150 * 86_400_000, 5)).toEqual([0, 3].map((m) => ici(2026, m, 1)));
    // À l'heure du lecteur : ici une heure de plus qu'à Greenwich.
    const paris = vi.spyOn(Date.prototype, "getTimezoneOffset").mockReturnValue(-60);
    const h = 3_600_000;
    expect(D.graduations(0, 24 * h, 5)).toEqual([5, 11, 17, 23].map((x) => x * h));
    paris.mockRestore();
  });

  it("écrit une date selon l'étendue", () => {
    const t = ici(2026, 11, 25, 14, 30, 5);
    const jour = 86_400_000;
    expect(D.dateCourte(t, 600_000)).toBe("14:30:05");
    expect(D.dateCourte(t, 600_001)).toBe("14:30");
    expect(D.dateCourte(t, jour)).toBe("14:30");
    expect(D.dateCourte(t, jour + 1)).toMatch(/^25 déc\.?,? (à )?14:30$/);
    expect(D.dateCourte(t, 7 * jour)).toMatch(/14:30$/);
    expect(D.dateCourte(t, 7 * jour + 1)).toMatch(/^25 déc\.?$/);
    expect(D.dateCourte(t, 366 * jour)).toMatch(/^25 déc\.?$/);
    // Minuit dit le jour, sauf quand on regarde les secondes.
    const minuit = ici(2026, 11, 25);
    expect(D.dateCourte(minuit, jour)).toMatch(/^25 déc\.?$/);
    expect(D.dateCourte(minuit, 3 * jour)).toMatch(/^25 déc\.?$/);
    expect(D.dateCourte(minuit, 600_000)).toBe("00:00:00");
    expect(D.dateCourte(ici(2026, 11, 25, 14), jour)).toBe("14:00");
    for (const [m, s, dit] of [[30, 0, "00:30"], [0, 30, "00:00"]] as const) expect(D.dateCourte(ici(2026, 11, 25, 0, m, s), jour)).toBe(dit);
    expect(D.dateCourte(t, 367 * jour)).toMatch(/^déc\.? 2026$/);
  });

  it("écrit nombres et cellules à la française", () => {
    const e = (v: number) => D.ecrireNombre(v).replace(/\s/g, " ");
    expect(e(12345678)).toBe("12 345 678");
    expect(e(3.14159265)).toBe("3,14159");
    expect(e(0)).toBe("0");
    expect(e(0.0000012)).toBe("0,0000012");
    expect(e(1e-6)).toBe("0,000001");
    expect(e(-2.5e-9)).toBe("-2,500e-9");
    expect(e(1e15)).toBe("1,000e+15");
    expect(D.ecrire(null, "nombre")).toBe("");
    expect(D.ecrire(1.5, "nombre")).toBe("1,5");
    expect(D.ecrire("1e20", "texte")).toBe("1e20");
    expect(D.ecrire(ici(2026, 11, 25, 14, 30, 5), "date")).toBe("25/12/2026 14:30:05");
  });
});
