import { beforeEach, describe, expect, it, vi } from "vitest";

import { creerCouches } from "./couche";

/** Un historique de navigateur : `back()` prévient la page, comme le bouton retour. */
function navigateur() {
  const cible = new EventTarget();
  const pile: unknown[] = [null];
  const history = {
    get state() {
      return pile.at(-1);
    },
    pushState: vi.fn((s: unknown) => void pile.push(s)),
    replaceState: vi.fn((s: unknown) => void (pile[pile.length - 1] = s)),
    back: vi.fn(() => {
      pile.pop();
      cible.dispatchEvent(new Event("popstate"));
    }),
  };
  return {
    pile,
    w: { history, addEventListener: cible.addEventListener.bind(cible), removeEventListener: cible.removeEventListener.bind(cible) },
  };
}

describe("ce qui s'ouvre par-dessus une vue du téléphone", () => {
  let n: ReturnType<typeof navigateur>;
  beforeEach(() => (n = navigateur()));

  it("le bouton retour du navigateur ferme la carte ouverte", () => {
    const c = creerCouches(n.w);
    expect(c.courante()).toBeNull();
    c.ouvrir({ sorte: "carte", id: "a" });
    expect(c.courante()).toEqual({ sorte: "carte", id: "a" });
    expect(n.pile).toHaveLength(2);
    expect(n.w.history.pushState).toHaveBeenCalledWith({ couche: { sorte: "carte", id: "a" } }, "");
    n.w.history.back();
    expect(c.courante()).toBeNull();
  });

  it("passer à la carte suivante ne remplit pas l'historique", () => {
    const c = creerCouches(n.w);
    c.ouvrir({ sorte: "carte", id: "a" });
    c.ouvrir({ sorte: "carte", id: "b" });
    expect(c.courante()).toEqual({ sorte: "carte", id: "b" });
    expect(n.w.history.replaceState).toHaveBeenLastCalledWith({ couche: { sorte: "carte", id: "b" } }, "");
    expect(n.pile).toHaveLength(2);
  });

  it("fermer revient en arrière, et fermer deux fois ne quitte pas le projet", () => {
    const c = creerCouches(n.w);
    c.ouvrir({ sorte: "panneau" });
    c.fermer();
    expect(c.courante()).toBeNull();
    c.fermer();
    expect(n.w.history.back).toHaveBeenCalledTimes(1);
    expect(n.pile).toEqual([null]);
  });

  it("ce qui suit une fermeture attend que l'historique soit revenu", () => {
    const c = creerCouches(n.w);
    const ensuite = vi.fn(() => expect(c.courante()).toBeNull());
    c.fermer(ensuite);
    expect(ensuite).toHaveBeenCalledTimes(1);
    c.ouvrir({ sorte: "panneau" });
    c.fermer(ensuite);
    expect(ensuite).toHaveBeenCalledTimes(2);
    // Une fois seulement.
    c.ouvrir({ sorte: "panneau" });
    n.w.history.back();
    expect(ensuite).toHaveBeenCalledTimes(2);
  });

  it("rien ne bouge tant qu'une fenêtre quitte l'historique", () => {
    const attendent: (() => void)[] = [];
    const c = creerCouches(n.w, (f) => void attendent.push(f));
    const calmer = () => attendent.splice(0).forEach((f) => f());
    c.ouvrir({ sorte: "carte", id: "a" });
    expect(c.courante()).toBeNull();
    expect(n.pile).toHaveLength(1);
    calmer();
    expect(c.courante()).toEqual({ sorte: "carte", id: "a" });
    const ensuite = vi.fn();
    c.fermer(ensuite);
    expect(n.w.history.back).not.toHaveBeenCalled();
    calmer();
    expect(ensuite).toHaveBeenCalledTimes(1);
    expect(c.courante()).toBeNull();
  });

  it("deux appuis avant que le navigateur ait reculé ne font qu'un retour", () => {
    const c = creerCouches(n.w);
    const reculer = n.w.history.back.getMockImplementation()!;
    n.w.history.back.mockImplementation(() => {});
    c.ouvrir({ sorte: "carte", id: "a" });
    const ensuite = vi.fn();
    c.fermer(() => ensuite());
    c.fermer(() => ensuite());
    expect(n.w.history.back).toHaveBeenCalledTimes(1);
    reculer();
    expect(ensuite).toHaveBeenCalledTimes(2);
    // Le suivant recule de nouveau.
    c.ouvrir({ sorte: "carte", id: "b" });
    c.fermer();
    expect(n.w.history.back).toHaveBeenCalledTimes(2);
  });

  it("une page rechargée repart sans rien d'ouvert", () => {
    n.pile[0] = { couche: { sorte: "carte", id: "vieille" } };
    expect(creerCouches(n.w).courante()).toBeNull();
    expect(n.pile).toEqual([null]);
    expect(n.w.history.replaceState).toHaveBeenCalledExactlyOnceWith(null, "");
  });

  it("un historique sans couche est laissé tel quel", () => {
    n.pile[0] = { autre: 1 };
    creerCouches(n.w);
    expect(n.pile).toEqual([{ autre: 1 }]);
  });

  it("n'écoute plus une fois arrêté", () => {
    const c = creerCouches(n.w);
    c.ouvrir({ sorte: "doc", id: "d" });
    c.arreter();
    n.w.history.back();
    expect(c.courante()).toEqual({ sorte: "doc", id: "d" });
  });
});
