// Le chien de garde d'une carte (docs/cartes.md § 4).

import { describe, expect, it, vi } from "vitest";

import { creerGarde } from "./garde";

const garde = () => {
  let t = 0;
  let visible = true;
  const figer = vi.fn();
  const g = creerGarde({ maintenant: () => t, visible: () => visible, figer });
  return {
    g,
    figer,
    avancer: (ms: number) => {
      t += ms;
      g.verifier();
    },
    cacher: (v: boolean) => (visible = !v),
  };
};

describe("le chien de garde", () => {
  it("attend 10 s au premier chargement, puis 5 s entre deux battements", () => {
    const { g, figer, avancer } = garde();
    g.charger(true);
    avancer(9999);
    expect(figer).not.toHaveBeenCalled();
    g.battement();
    avancer(4999);
    expect(figer).not.toHaveBeenCalled();
    avancer(1);
    expect(figer).toHaveBeenCalledTimes(1);
    avancer(10_000);
    expect(figer).toHaveBeenCalledTimes(1);
  });

  it("le premier chargement dépassé fige aussi", () => {
    const { g, figer, avancer } = garde();
    g.charger(true);
    avancer(10_000);
    expect(figer).toHaveBeenCalledTimes(1);
    expect(g.fige()).toBe(true);
  });

  it("un rechargement attend 5 s", () => {
    const { g, figer, avancer } = garde();
    g.charger(false);
    avancer(4999);
    expect(figer).not.toHaveBeenCalled();
    avancer(1);
    expect(figer).toHaveBeenCalledTimes(1);
    // Rechargée, elle repart.
    g.charger(false);
    expect(g.fige()).toBe(false);
    avancer(1000);
    g.battement();
    avancer(4000);
    expect(figer).toHaveBeenCalledTimes(1);
  });

  it("un logiciel entier a trois fois plus de temps", () => {
    const { g, figer, avancer } = garde();
    g.charger(true, true);
    avancer(29_999);
    g.battement();
    avancer(14_999);
    expect(figer).not.toHaveBeenCalled();
    avancer(1);
    expect(figer).toHaveBeenCalledTimes(1);
    g.charger(false, true);
    avancer(14_999);
    expect(g.fige()).toBe(false);
    avancer(1);
    expect(figer).toHaveBeenCalledTimes(2);
    // Sans son plugin, elle redevient une carte comme les autres.
    g.charger(false);
    avancer(5000);
    expect(figer).toHaveBeenCalledTimes(3);
  });

  it("une page cachée ne fige rien, et repart à son retour", () => {
    const { g, figer, avancer, cacher } = garde();
    g.charger(false);
    cacher(true);
    avancer(60_000);
    expect(figer).not.toHaveBeenCalled();
    cacher(false);
    avancer(1);
    expect(figer).not.toHaveBeenCalled();
    avancer(4999);
    expect(figer).toHaveBeenCalledTimes(1);
  });

  it("ne surveille rien avant le chargement ni après l'arrêt", () => {
    const { g, figer, avancer } = garde();
    expect(g.fige()).toBe(false);
    avancer(60_000);
    g.charger(false);
    g.arreter();
    avancer(60_000);
    expect(figer).not.toHaveBeenCalled();
  });
});
