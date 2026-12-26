import { afterEach, describe, expect, it } from "vitest";

import { actorColor, nommerActeurs, repartir } from "./couleurs";

afterEach(() => nommerActeurs([]));

describe("repartir", () => {
  // Leur couleur seule : a, i → 2 (97 mod 8 + 1, 105 mod 8 + 1) ; b → 3.
  it("chacun garde sa couleur tant qu'elle est libre", () => {
    expect(repartir(["a", "b"])).toEqual({ a: 2, b: 3 });
  });
  it("une couleur déjà prise passe à la suivante libre ; le premier garde la sienne", () => {
    expect(repartir(["a", "i", "b"])).toEqual({ a: 2, i: 3, b: 4 });
    expect(repartir(["i", "a"])).toEqual({ i: 2, a: 3 });
  });
  it("après la huitième vient la première", () => {
    // g → 8, o → 8.
    expect(repartir(["g", "o"])).toEqual({ g: 8, o: 1 });
  });
  it("au-delà de huit, les couleurs reviennent, une fois chacune", () => {
    const n = Object.values(repartir(Array.from({ length: 10 }, (_, i) => `x${i}`)));
    expect(new Set(n.slice(0, 8)).size).toBe(8);
    expect(new Set(n.slice(8)).size).toBe(2);
  });
  it("le même deux fois compte une fois", () => {
    expect(repartir(["a", "a", "i"])).toEqual({ a: 2, i: 3 });
  });
});

describe("actorColor", () => {
  it("suit la répartition des acteurs du projet, et celle de l'identifiant sinon", () => {
    expect(actorColor("i")).toBe("var(--presence-2)");
    nommerActeurs(["a", "i"]);
    expect(actorColor("i")).toBe("var(--presence-3)");
    expect(actorColor("q")).toBe("var(--presence-2)");
  });
});
