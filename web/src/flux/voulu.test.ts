import { expect, it } from "vitest";

import { prendreFlux, vouloirFlux } from "./voulu";

it("le flux demandé se prend une fois", () => {
  expect(prendreFlux()).toBeNull();
  vouloirFlux("f1");
  expect(prendreFlux()).toBe("f1");
  expect(prendreFlux()).toBeNull();
});
