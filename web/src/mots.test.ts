import { describe, expect, it } from "vitest";

import { de } from "./mots";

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
