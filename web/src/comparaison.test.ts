import { describe, expect, it } from "vitest";

import { choisirLangue } from "./langues/langue";
import { type Pixels, SEUIL, ecarts, partDite } from "./comparaison";

const image = (width: number, ...pixels: number[][]): Pixels => ({
  width,
  height: pixels.length / width,
  data: new Uint8ClampedArray(pixels.flatMap((p) => (p.length === 4 ? p : [...p, 255]))),
});
const px = (p: Pixels, i: number) => [...p.data.slice(i * 4, i * 4 + 4)];
const ROUGE: [number, number, number] = [200, 0, 0];
const [NOIR, BLANC] = [[0, 0, 0], [255, 255, 255]];

describe("comparer deux images", () => {
  it("colore ce qui a changé, garde le reste en pâle", () => {
    const e = ecarts(image(2, NOIR, NOIR), image(2, NOIR, BLANC), ROUGE);
    expect(px(e, 0)).toEqual([199, 199, 199, 255]);
    expect(px(e, 1)).toEqual([200, 0, 0, 255]);
    expect(e.part).toBe(0.5);
  });

  it("ne compte pas un écart qui ne se voit pas", () => {
    const gris = (v: number) => image(1, [0, v, 0]);
    expect(ecarts(gris(100), gris(100 + SEUIL), ROUGE).part).toBe(0);
    expect(ecarts(gris(100), gris(101 + SEUIL), ROUGE).part).toBe(1);
    expect(ecarts(gris(101 + SEUIL), gris(100), ROUGE).part).toBe(1);
  });

  it("prend la plus grande des deux tailles : ce qui dépasse a changé", () => {
    const e = ecarts(image(1, BLANC), image(2, BLANC, BLANC, BLANC, BLANC), ROUGE);
    expect([e.width, e.height, e.part]).toEqual([2, 2, 0.75]);
    expect(px(e, 0)).toEqual([255, 255, 255, 255]);
    const f = ecarts(image(1, NOIR, NOIR), image(1, NOIR), ROUGE);
    expect([f.width, f.height, f.part]).toEqual([1, 2, 0.5]);
  });

  it("compare ligne à ligne ; un coin que personne n'a ne change pas", () => {
    const e = ecarts(image(2, NOIR, BLANC, BLANC, NOIR), image(2, NOIR, BLANC, NOIR, NOIR), ROUGE);
    expect([0, 1, 2, 3].map((i) => px(e, i)[1])).toEqual([199, 255, 0, 199]);
    // L'une plus large, l'autre plus haute.
    const coin = ecarts(image(2, NOIR, NOIR), image(1, NOIR, NOIR), ROUGE);
    expect(px(coin, 3)).toEqual([255, 255, 255, 255]);
    expect(coin.part).toBe(0.5);
  });

  it("regarde chaque couleur", () => {
    for (const autre of [[50, 0, 0], [0, 50, 0], [0, 0, 50]]) {
      expect(ecarts(image(1, NOIR), image(1, autre), ROUGE).part).toBe(1);
      expect(px(ecarts(image(1, autre), image(1, autre), ROUGE), 0)).toEqual([203, 203, 203, 255]);
    }
    expect(px(ecarts(image(1, NOIR), image(1, BLANC), [1, 2, 3]), 0)).toEqual([1, 2, 3, 255]);
  });

  it("lit le transparent sur du blanc", () => {
    expect(ecarts(image(1, [0, 0, 0, 0]), image(1, BLANC), ROUGE).part).toBe(0);
    expect(ecarts(image(1, [0, 0, 0, 0]), image(1, NOIR), ROUGE).part).toBe(1);
  });

  it("mêle au blanc ce qui est à demi transparent", () => {
    // Un cinquième d'opacité sur du papier : 100 se lit 224.
    const voile = image(1, [100, 100, 100, 51]);
    const plein = image(1, [224, 224, 224]);
    expect(ecarts(voile, plein, ROUGE).part).toBe(0);
    expect(ecarts(plein, voile, ROUGE).part).toBe(0);
  });

  it("au seuil juste, sur chaque couleur, rien n'a changé", () => {
    for (let c = 0; c < 3; c++) {
      const a = (v: number) => image(1, [0, 1, 2].map((i) => (i === c ? v : 0)));
      expect(ecarts(a(0), a(SEUIL), ROUGE).part).toBe(0);
      expect(ecarts(a(0), a(SEUIL + 1), ROUGE).part).toBe(1);
    }
  });

  it("une image vide n'a rien qui change", () => {
    const rien: Pixels = { width: 0, height: 0, data: new Uint8ClampedArray() };
    expect(ecarts(rien, rien, ROUGE).part).toBe(0);
  });

  it.each([
    [0, "Aucune différence visible"],
    [0.0009, "Moins de 0,1 % a changé"],
    [0.001, "0,1 % a changé"],
    [0.0234, "2,3 % a changé"],
    [1, "100 % a changé"],
  ])("dit %s", (part, mot) => expect(partDite(part)).toBe(mot));
});

it("la part changée s'écrit à la façon de la région", () => {
  choisirLangue("en", { "{part} % a changé": "{part}% changed" });
  expect(partDite(0.1234)).toBe("12.3% changed");
  choisirLangue("fr", {});
});
