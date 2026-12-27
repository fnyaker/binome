import { describe, expect, it } from "vitest";

import { ENTREE, RETOUR, frappes } from "./clavier";

describe("clavier d'un téléphone", () => {
  it("envoie ce qui s'ajoute, une touche par caractère", () => {
    expect(frappes("", "aé")).toEqual([0x61, 0xe9]);
    expect(frappes("ab", "abc")).toEqual([0x63]);
    expect(frappes("", "ÿĀ€")).toEqual([0xff, 0x01000100, 0x010020ac]);
    // Un caractère hors du plan de base ne fait qu'une touche.
    expect(frappes("", "𝄞")).toEqual([0x0101d11e]);
  });

  it("efface ce qui part, puis écrit ce qui le remplace", () => {
    expect(frappes("abc", "ab")).toEqual([RETOUR]);
    expect(frappes("bonjou", "bonsoir")).toEqual([RETOUR, RETOUR, RETOUR, 0x73, 0x6f, 0x69, 0x72]);
    expect(frappes("a𝄞", "a")).toEqual([RETOUR]);
    expect(frappes("abc", "abc")).toEqual([]);
  });

  it("dit la touche Entrée", () => {
    expect(frappes("", "\n")).toEqual([ENTREE]);
  });
});
