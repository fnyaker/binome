import { beforeEach, describe, expect, it, vi } from "vitest";

import { creerVoisinage, joignable } from "./voisinage";

describe("les cartes d'un même processus", () => {
  let v: ReturnType<typeof creerVoisinage>;
  const carte = (id: string) => ({ id, recharger: vi.fn() });
  beforeEach(() => (v = creerVoisinage()));

  it("seule, une carte figée est la coupable et repart ailleurs", () => {
    const a = carte("a");
    v.charger(a);
    expect(v.gels("a")).toBe(0);
    expect(v.geler(a)).toBe(true);
    expect(a.recharger).not.toHaveBeenCalled();
    expect(v.gels("a")).toBe(1);
    // Restée figée, elle n'est pas la voisine de la suivante.
    const b = carte("b");
    v.charger(b);
    expect(v.geler(b)).toBe(true);
    expect(a.recharger).not.toHaveBeenCalled();
  });

  it("à plusieurs, chacune repart dans son processus, puis la coupable se dénonce", () => {
    const [a, b, partie] = [carte("a"), carte("b"), carte("c")];
    for (const c of [a, b, partie]) v.charger(c);
    v.sortir(partie);
    expect(v.geler(a)).toBe(false);
    expect(a.recharger).toHaveBeenCalledOnce();
    expect(b.recharger).toHaveBeenCalledOnce();
    expect(partie.recharger).not.toHaveBeenCalled();
    expect([v.gels("a"), v.gels("b"), v.gels("c")]).toEqual([1, 1, 0]);
    v.charger(a);
    v.charger(b);
    // Une carte arrivée depuis n'est pas en cause.
    const nouvelle = carte("n");
    v.charger(nouvelle);
    v.charger(carte("m"));
    expect(v.geler(b)).toBe(true);
    expect(v.gels("b")).toBe(2);
    expect(nouvelle.recharger).not.toHaveBeenCalled();
    expect(a.recharger).toHaveBeenCalledOnce();
  });

  it("une carte isolée ne compte plus parmi les autres", () => {
    const [a, b] = [carte("a"), carte("b")];
    v.charger(a);
    v.charger(b);
    v.geler(a);
    v.charger(a);
    const seule = carte("n");
    v.charger(seule);
    expect(v.geler(seule)).toBe(true);
  });
});

describe("les noms *.localhost", () => {
  it("n'essaie que ceux-là, et retient la réponse", async () => {
    const aller = vi.fn(async () => new Response());
    expect(await joignable("http://localhost:7071/c/x", aller)).toBe(false);
    expect(await joignable("https://pc.exemple.ts.net:7071/c/x", aller)).toBe(false);
    expect(aller).not.toHaveBeenCalled();
    expect(await joignable("http://carte-x-1.localhost:7071/c/x?theme=encre", aller)).toBe(true);
    expect(await joignable("http://carte-y-1.localhost:7071/c/y", aller)).toBe(true);
    expect(aller.mock.calls).toEqual([["http://carte-x-1.localhost:7071/binome.css", { mode: "no-cors" }]]);
  });

  it("un navigateur qui ne les connaît pas garde l'origine commune", async () => {
    const aller = vi.fn(async () => {
      throw new TypeError("introuvable");
    });
    expect(await joignable("http://carte-x-1.localhost:9/c/x", aller)).toBe(false);
  });
});
