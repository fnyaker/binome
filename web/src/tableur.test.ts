import { describe, expect, it } from "vitest";

import { TROP_GROS, basculerTri, deLignes, filtrer, ordonner } from "./tableur";

const l = [
  ["Nom", "Prix", "Date"],
  ["vis", "2,5", "12/01/2026"],
  ["Écrou", "10", "03/02/2025"],
  ["rondelle", "", "01/01/2026"],
];

describe("la table d'un fichier", () => {
  it("prend ses noms de la première ligne", () => {
    const t = deLignes(l);
    expect(t.noms).toEqual(["Nom", "Prix", "Date"]);
    expect(t.lignes.map((x) => x.n)).toEqual([2, 3, 4]);
    expect(t.lignes[0].cellules).toEqual(["vis", "2,5", "12/01/2026"]);
    expect(t.nombres).toEqual([false, true, false]);
  });
  it("sans noms, les colonnes prennent une lettre", () => {
    const t = deLignes([["1", "a"], ["2", "b"]]);
    expect(t.noms).toEqual(["A", "B"]);
    expect(t.lignes.map((x) => x.n)).toEqual([1, 2]);
  });
  it("au-delà de Z viennent AA, AB…", () => {
    expect(deLignes([Array.from({ length: 28 }, (_, i) => String(i))]).noms.slice(25)).toEqual(["Z", "AA", "AB"]);
  });
  it("complète les lignes courtes et les noms absents", () => {
    const t = deLignes([["Nom"], ["a", "b", "c"]]);
    expect(t.noms).toEqual(["Nom", "B", "C"]);
    expect(deLignes([["Nom", "X"], ["a"]]).lignes[0].cellules).toEqual(["a", ""]);
  });
  it("une date en première ligne est déjà une donnée ; un nom blanc prend sa lettre", () => {
    expect(deLignes([["Nom", "01/01/2026"], ["a", "02/01/2026"]]).lignes).toHaveLength(2);
    expect(deLignes([[" Nom ", "  "], ["a", "b"]]).noms).toEqual(["Nom", "B"]);
  });
  it("une colonne est de nombres si toutes ses cellules écrites en sont", () => {
    expect(deLignes([["A", "B", "C"], ["1", "", "1"], ["  ", "", "x"]]).nombres).toEqual([true, false, false]);
  });
  it("une seule ligne reste une donnée, une table vide est vide", () => {
    expect(deLignes([["a", "b"]])).toMatchObject({ noms: ["A", "B"], lignes: [{ n: 1, cellules: ["a", "b"] }] });
    expect(deLignes([])).toEqual({ noms: [], lignes: [], nombres: [] });
  });
});

describe("trier et filtrer", () => {
  const t = deLignes(l);
  const noms = (x: { cellules: string[] }[]) => x.map((r) => r.cellules[0]);
  it("les nombres comme des nombres, les dates comme des dates, les mots comme en français", () => {
    expect(noms(ordonner(t.lignes, { colonne: 1, sens: 1 }))).toEqual(["vis", "Écrou", "rondelle"]);
    expect(noms(ordonner(t.lignes, { colonne: 2, sens: 1 }))).toEqual(["Écrou", "rondelle", "vis"]);
    expect(noms(ordonner(t.lignes, { colonne: 0, sens: 1 }))).toEqual(["Écrou", "rondelle", "vis"]);
  });
  it("une cellule vide reste en bas dans les deux sens", () => {
    expect(noms(ordonner(t.lignes, { colonne: 1, sens: -1 }))).toEqual(["Écrou", "vis", "rondelle"]);
  });
  it("mêlés, les nombres passent avant les mots", () => {
    const m = deLignes([["Ref"], ["b"], ["10"], ["9"], ["a"]]).lignes;
    expect(noms(ordonner(m, { colonne: 0, sens: 1 }))).toEqual(["9", "10", "a", "b"]);
    expect(noms(ordonner(m, { colonne: 0, sens: -1 }))).toEqual(["b", "a", "10", "9"]);
  });
  it("à égalité, l'ordre du fichier reste, et la liste reçue ne bouge pas", () => {
    const e = deLignes([["N", "V"], ["un", "1"], ["deux", "1"]]).lignes;
    expect(noms(ordonner(e, { colonne: 1, sens: -1 }))).toEqual(["un", "deux"]);
    expect(ordonner(e, null)).toBe(e);
    ordonner(e, { colonne: 0, sens: 1 });
    expect(noms(e)).toEqual(["un", "deux"]);
  });
  it("un en-tête se trie, s'inverse, puis se relâche", () => {
    expect(basculerTri(null, 2)).toEqual({ colonne: 2, sens: 1 });
    expect(basculerTri({ colonne: 2, sens: 1 }, 2)).toEqual({ colonne: 2, sens: -1 });
    expect(basculerTri({ colonne: 2, sens: -1 }, 2)).toBeNull();
    expect(basculerTri({ colonne: 1, sens: -1 }, 2)).toEqual({ colonne: 2, sens: 1 });
  });
  it("filtre sans se soucier des accents ni des majuscules, tous les mots", () => {
    expect(noms(filtrer(t.lignes, "ecrou"))).toEqual(["Écrou"]);
    expect(noms(filtrer(t.lignes, "2026 VIS"))).toEqual(["vis"]);
    expect(noms(filtrer(t.lignes, "2026 écrou"))).toEqual([]);
    expect(filtrer(t.lignes, "  ")).toBe(t.lignes);
  });
  it("les espaces autour d'une cellule ne comptent pas, une cellule blanche est vide", () => {
    const e = deLignes([["N"], ["  "], [" b"], ["a"], [""], ["c"]]).lignes;
    expect(noms(ordonner(e, { colonne: 0, sens: 1 }))).toEqual(["a", " b", "c", "  ", ""]);
    expect(noms(ordonner(e, { colonne: 0, sens: -1 }))).toEqual(["c", " b", "a", "  ", ""]);
  });
  it("un nombre passe avant tout mot, et les numéros des mots se comptent", () => {
    const e = deLignes([["N"], ["(b)"], ["5"], ["(a)"], ["4"]]).lignes;
    expect(noms(ordonner(e, { colonne: 0, sens: 1 }))).toEqual(["4", "5", "(a)", "(b)"]);
    const v = deLignes([["N"], ["vis 10"], ["vis 9"]]).lignes;
    expect(noms(ordonner(v, { colonne: 0, sens: 1 }))).toEqual(["vis 9", "vis 10"]);
  });
  it("un mot cherché ne chevauche pas deux cellules", () => {
    expect(filtrer(t.lignes, "vis2")).toEqual([]);
  });
  it("s'arrête à une taille que le navigateur sait tenir", () => {
    expect(TROP_GROS).toBe(20 * 1024 * 1024);
  });
});
