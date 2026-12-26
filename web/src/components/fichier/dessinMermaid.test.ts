import { describe, expect, it } from "vitest";

import { expliquerMermaid } from "./dessinMermaid";

describe("une erreur de Mermaid se dit en français", () => {
  it("avec sa ligne et son extrait", () => {
    expect(expliquerMermaid(new Error("Error at line 3, column 5: Expecting 'X'\nA -->\n----^\nautre"))).toBe(
      "Erreur à la ligne 3, colonne 5 :\nA -->\n----^\nMermaid dit : Expecting 'X'",
    );
    expect(expliquerMermaid(new Error("Parse error on line 2:\nA --\n---^\nExpecting"))).toBe("Erreur à la ligne 2 :\nA --\n---^");
  });
  it("sans genre de diagramme, dit quoi écrire", () => {
    expect(expliquerMermaid(new Error("No diagram type detected matching given configuration for text: a"))).toMatch(/^La première ligne doit dire/);
  });
  it("et le reste, tel que Mermaid le dit", () => {
    expect(expliquerMermaid("boum")).toBe("Ce diagramme ne se dessine pas. Mermaid dit : boum");
    expect(expliquerMermaid(undefined)).toBe("Ce diagramme ne se dessine pas. Mermaid dit : undefined");
  });
});
