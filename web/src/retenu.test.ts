import { afterEach, expect, it, vi } from "vitest";

import { creerRetenu } from "./retenu";

afterEach(() => {
  vi.restoreAllMocks();
  localStorage.clear();
});

it("ce navigateur retient un oui ou un non", () => {
  const [vu, voir] = creerRetenu("essai");
  expect(vu()).toBe(false);
  voir(true);
  expect([vu(), localStorage.getItem("binome.essai")]).toEqual([true, "oui"]);
  expect(creerRetenu("essai")[0]()).toBe(true);
  expect(creerRetenu("autre")[0]()).toBe(false);
  voir(false);
  expect([vu(), creerRetenu("essai")[0]()]).toEqual([false, false]);
});

it("sans place pour le retenir, il vaut jusqu'au rechargement", () => {
  const [vu, voir] = creerRetenu("essai");
  vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
    throw new Error("plein");
  });
  voir(true);
  expect(vu()).toBe(true);
});
