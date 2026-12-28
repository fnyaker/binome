import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { creerRetours } from "./retours";

/** Un historique de navigateur : `go` prévient la page plus tard, comme le vrai. */
function navigateur() {
  const cible = new EventTarget();
  let pile: unknown[] = [{ couche: "carte" }];
  let ici = 0;
  const go = vi.fn((n: number) => {
    setTimeout(() => {
      ici += n;
      cible.dispatchEvent(new Event("popstate"));
    });
  });
  const history = {
    get state() {
      return pile[ici];
    },
    replaceState: vi.fn((s: unknown) => void (pile[ici] = s)),
    pushState: vi.fn((s: unknown) => {
      pile = [...pile.slice(0, ici + 1), s];
      ici++;
    }),
    go,
  };
  const w = { history, addEventListener: cible.addEventListener.bind(cible) };
  return { w, go, ou: () => ici, avancer: () => go(1), poser: (s: unknown) => void (pile[ici] = s) };
}

describe("le bouton retour du téléphone", () => {
  let n: ReturnType<typeof navigateur>;
  let r: ReturnType<typeof creerRetours>;
  const ferme = vi.fn();
  const ouvrir = (nom: string) => r.ouvrir(() => ferme(nom));
  beforeEach(() => {
    vi.useFakeTimers();
    ferme.mockClear();
    n = navigateur();
    r = creerRetours(n.w);
  });
  afterEach(() => void vi.useRealTimers());
  const retour = (pas = -1) => {
    n.go(pas);
    vi.runAllTimers();
  };

  it("« quandCalme » agit tout de suite si rien ne part de l'historique", () => {
    const fait = vi.fn();
    r.quandCalme(fait);
    expect(fait).toHaveBeenCalledTimes(1);
    ouvrir("fenêtre");
    r.quandCalme(fait);
    expect(fait).toHaveBeenCalledTimes(2);
    expect(n.go).not.toHaveBeenCalled();
  });

  it("« quandCalme » attend qu'une fenêtre retirée ait rendu son entrée, une seule fois", () => {
    const fait = vi.fn(() => expect(n.ou()).toBe(0));
    ouvrir("fenêtre").retirer();
    r.quandCalme(() => fait());
    expect(fait).not.toHaveBeenCalled();
    // Un retour déjà demandé : on attend le même.
    r.quandCalme(fait);
    vi.runAllTimers();
    expect(fait).toHaveBeenCalledTimes(2);
    expect(n.go).toHaveBeenCalledExactlyOnceWith(-1);
    ouvrir("autre");
    retour();
    expect(fait).toHaveBeenCalledTimes(2);
  });

  it("laisse agir une fois la fenêtre sortie de l'historique", () => {
    const fait = vi.fn(() => expect(n.ou()).toBe(0));
    ouvrir("fenêtre").retirer();
    r.apres(fait);
    expect(fait).not.toHaveBeenCalled();
    vi.runAllTimers();
    expect(fait).toHaveBeenCalledTimes(1);
    // Un retour suivant ne recommence pas ; sans rien à retirer, c'est tout de suite.
    ouvrir("autre");
    retour();
    expect(fait).toHaveBeenCalledTimes(1);
    r.apres(fait);
    vi.runAllTimers();
    expect(fait).toHaveBeenCalledTimes(2);
  });

  it("ferme la rubrique, puis la fenêtre, puis rien d'autre", () => {
    ouvrir("fenêtre");
    ouvrir("rubrique");
    expect(n.ou()).toBe(2);
    // Ce que le projet y a mis reste lisible (couche.ts).
    expect(n.w.history.state).toEqual({ couche: "carte", retours: 2 });
    retour();
    expect(ferme.mock.calls).toEqual([["rubrique"]]);
    retour();
    expect(ferme.mock.calls).toEqual([["rubrique"], ["fenêtre"]]);
    expect(n.ou()).toBe(0);
  });

  it("revenir de deux pas d'un coup ferme les deux, le dessus d'abord", () => {
    ouvrir("fenêtre");
    ouvrir("rubrique");
    retour(-2);
    expect(ferme.mock.calls).toEqual([["rubrique"], ["fenêtre"]]);
  });

  it("le bouton Fermer passe par l'historique, qui ne garde rien", () => {
    const fenetre = ouvrir("fenêtre");
    const rubrique = ouvrir("rubrique");
    rubrique.fermer();
    // Un double appui ne revient pas deux fois.
    rubrique.fermer();
    expect(ferme).not.toHaveBeenCalled();
    vi.runAllTimers();
    expect(ferme.mock.calls).toEqual([["rubrique"]]);
    ouvrir("rubrique");
    fenetre.fermer();
    vi.runAllTimers();
    expect(ferme.mock.calls).toEqual([["rubrique"], ["rubrique"], ["fenêtre"]]);
    expect(n.ou()).toBe(0);
  });

  it("une fenêtre retirée par la page rend son entrée, sans rien fermer", () => {
    const f = ouvrir("fenêtre");
    f.retirer();
    f.retirer();
    vi.runAllTimers();
    expect(ferme).not.toHaveBeenCalled();
    expect(n.go).toHaveBeenCalledExactlyOnceWith(-1);
    expect(n.ou()).toBe(0);
  });

  it("une fenêtre retirée avec sa rubrique rend les deux entrées", () => {
    ouvrir("dessous");
    const f = ouvrir("fenêtre");
    const rubrique = ouvrir("rubrique");
    rubrique.retirer();
    f.retirer();
    vi.runAllTimers();
    expect(n.go).toHaveBeenCalledExactlyOnceWith(-2);
    expect(ferme).not.toHaveBeenCalled();
    retour();
    expect(ferme.mock.calls).toEqual([["dessous"]]);
  });

  it("une fenêtre qui en remplace une autre reprend son entrée", () => {
    ouvrir("une").retirer();
    const b = ouvrir("autre");
    vi.runAllTimers();
    expect(n.go).not.toHaveBeenCalled();
    expect(n.ou()).toBe(1);
    b.fermer();
    vi.runAllTimers();
    expect(ferme.mock.calls).toEqual([["autre"]]);
    expect(n.ou()).toBe(0);
  });

  it("fermée par l'historique, la retirer ensuite ne fait rien", () => {
    const f = ouvrir("fenêtre");
    f.fermer();
    vi.runAllTimers();
    f.retirer();
    vi.runAllTimers();
    expect(n.go).toHaveBeenCalledTimes(1);
  });

  it("une fenêtre restée ouverte après le retour se ferme encore par son bouton", () => {
    const f = ouvrir("fenêtre");
    retour();
    f.fermer();
    expect(ferme).toHaveBeenCalledTimes(2);
    expect(n.go).toHaveBeenCalledTimes(1);
  });

  it("la page partie ailleurs n'est pas ramenée en arrière", () => {
    const f = ouvrir("fenêtre");
    n.w.history.pushState(null);
    f.retirer();
    vi.runAllTimers();
    expect(n.go).not.toHaveBeenCalled();
    // La fenêtre suivante a une entrée à elle.
    ouvrir("autre");
    retour();
    expect(ferme.mock.calls).toEqual([["autre"]]);
  });

  it("une page rechargée repart sans rien d'ouvert", () => {
    expect(n.w.history.replaceState).not.toHaveBeenCalled();
    n.poser({ couche: "carte", retours: 2 });
    r = creerRetours(n.w);
    expect(n.w.history.state).toEqual({ couche: "carte", retours: 0 });
    ouvrir("fenêtre");
    retour();
    expect(ferme).toHaveBeenCalledTimes(1);
  });

  it("avancer vers une entrée fermée ne rouvre ni ne ferme rien", () => {
    ouvrir("fenêtre");
    retour();
    n.avancer();
    vi.runAllTimers();
    expect(ferme).toHaveBeenCalledTimes(1);
    // On n'y reste pas : sinon le retour suivant ne ferait rien.
    expect(n.ou()).toBe(0);
  });

  it("avancer vers une rubrique fermée revient à la fenêtre, toujours ouverte", () => {
    ouvrir("fenêtre");
    ouvrir("rubrique");
    retour();
    n.avancer();
    vi.runAllTimers();
    expect(ferme.mock.calls).toEqual([["rubrique"]]);
    expect(n.ou()).toBe(1);
  });
});
