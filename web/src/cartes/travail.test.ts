import { afterEach, expect, it } from "vitest";

import { noterTravail, travailEnCours } from "./travail";

afterEach(() => ["a", "b"].forEach((c) => noterTravail(c, false)));

it("la page ne se ferme pas sans prévenir tant qu'une carte garde un travail", () => {
  const retenue = () => !window.dispatchEvent(new Event("beforeunload", { cancelable: true }));
  const vu = () => [travailEnCours(), retenue()];
  expect(vu()).toEqual([false, false]);
  noterTravail("a", true);
  noterTravail("b", true);
  noterTravail("a", false);
  expect(vu()).toEqual([true, true]);
  noterTravail("b", false);
  expect(vu()).toEqual([false, false]);
});
