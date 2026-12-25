import { describe, expect, it } from "vitest";

import { compter, de } from "./mots";

it("accorde un compte : zéro et un sont au singulier", () => {
  expect([0, 1, 2, 12].map((n) => compter(n, "élément"))).toEqual(["0 élément", "1 élément", "2 éléments", "12 éléments"]);
});

describe("devant un nom", () => {
  it("« de » s'élide devant une voyelle, et là seulement", () => {
    expect(["Assistant", "Éva", "yves", "Bob", "Claude", "Hub", "3e"].map(de)).toEqual([
      "d'Assistant",
      "d'Éva",
      "d'yves",
      "de Bob",
      "de Claude",
      "de Hub",
      "de 3e",
    ]);
  });
});
