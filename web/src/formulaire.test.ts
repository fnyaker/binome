import { afterEach, describe, expect, it, vi } from "vitest";

import { formulaireGarde, garderFormulaire, reposables } from "./formulaire";

afterEach(() => {
  vi.restoreAllMocks();
  localStorage.clear();
});

describe("les réponses d'un formulaire", () => {
  const f = { base: "e1", reponses: { "5R": { value: "Ada" } } };

  it("se gardent par projet et par fichier, puis s'oublient", () => {
    expect(formulaireGarde("p", "a.pdf")).toBeNull();
    expect(garderFormulaire("p", "a.pdf", f)).toBe(true);
    expect(formulaireGarde("p", "a.pdf")).toEqual(f);
    expect(formulaireGarde("p", "b.pdf")).toBeNull();
    expect(formulaireGarde("q", "a.pdf")).toBeNull();
    garderFormulaire("p", "a.pdf", null);
    expect(localStorage).toHaveLength(0);
    expect(formulaireGarde("p", "a.pdf")).toBeNull();
  });

  it("un reste illisible ne compte pas", () => {
    for (const x of ["{", "{}", '{"base":"e"}', '{"reponses":{}}']) {
      localStorage.setItem("binome.formulaire.p.a.pdf", x);
      expect(formulaireGarde("p", "a.pdf")).toBeNull();
    }
  });

  it("dit quand il n'y a plus de place", () => {
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("plein");
    });
    expect(garderFormulaire("p", "a.pdf", f)).toBe(false);
  });

  it("ne repose que ce qui a encore son champ", () => {
    const r = { a: { value: 1 }, b: { value: 2 } };
    expect(reposables(r, ["b", "c"])).toEqual({ b: { value: 2 } });
    expect(reposables(r, [])).toEqual({});
  });
});
