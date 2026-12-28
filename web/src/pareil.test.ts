import { describe, expect, it } from "vitest";

import { memes, pareil } from "./pareil";

describe("pareil", () => {
  it("rend l'ancien quand rien n'a changé, le neuf sinon", () => {
    const avant = { a: [1, { b: 2 }] };
    expect(pareil(avant, { a: [1, { b: 2 }] })).toBe(avant);
    const apres = { a: [1, { b: 3 }] };
    expect(pareil(avant, apres)).toBe(apres);
    expect(pareil(null, apres)).toBe(apres);
    expect(pareil(undefined, apres)).toBe(apres);
  });
});

describe("memes", () => {
  it("garde chaque élément qui n'a pas changé, dans le nouvel ordre", () => {
    const avant = [{ id: "a", n: 1 }, { id: "b", n: 1 }, { id: "c", n: 1 }];
    const apres = [{ id: "c", n: 1 }, { id: "b", n: 2 }, { id: "d", n: 1 }];
    const l = memes(avant, apres);
    expect(l).toEqual(apres);
    expect(l[0]).toBe(avant[2]);
    expect(l[1]).toBe(apres[1]);
    expect(l[2]).toBe(apres[2]);
    expect(memes([], apres)).toEqual(apres);
  });
});
