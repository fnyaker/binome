import { expect, it } from "vitest";

import { compter } from "./mots";

it("accorde un compte : zéro et un sont au singulier", () => {
  expect([0, 1, 2, 12].map((n) => compter(n, "élément"))).toEqual(["0 élément", "1 élément", "2 éléments", "12 éléments"]);
});
