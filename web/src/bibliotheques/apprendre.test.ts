import { describe, expect, it } from "vitest";

import {
  type Pari,
  type Revision,
  bilan,
  dansCombien,
  garderFocus,
  jour,
  lireIntervalles,
  morceaux,
  plusTard,
  reviser,
  score,
  suivi,
  trancheDe,
  tranches,
  trier,
  verdict,
} from "./apprendre";

const paris = (sur: number, juste: number, n: number): Pari[] => Array.from({ length: n }, () => ({ sur, juste }));

describe("les jours", () => {
  it("un jour est celui du calendrier de l'humain", () => {
    expect(jour(new Date(2026, 0, 5, 23, 59))).toBe("2026-01-05");
    expect(jour(new Date(2026, 11, 26, 0, 0))).toBe("2026-12-26");
  });

  it("compte en jours, au travers des mois et des changements d'heure", () => {
    expect(plusTard("2026-12-30", 3)).toBe("2027-01-02");
    expect(plusTard("2028-02-28", 1)).toBe("2028-02-29");
    expect(plusTard("2026-03-28", 2)).toBe("2026-03-30");
    expect(plusTard("2026-10-24", 2)).toBe("2026-10-26");
    expect(plusTard("2026-05-05", 0)).toBe("2026-05-05");
  });

  it("dit dans combien de temps", () => {
    const d = (j: string) => dansCombien(j, "2026-03-28");
    expect([d("2026-03-27"), d("2026-03-28"), d("2026-03-29"), d("2026-03-30"), d("2026-04-28")]).toEqual([
      "aujourd'hui", "aujourd'hui", "demain", "dans 2 jours", "dans 31 jours",
    ]);
  });
});

describe("la révision espacée (Leitner)", () => {
  const I = [1, 3, 7];

  it("lit les intervalles du réglage, ou garde ceux d'origine", () => {
    expect(lireIntervalles("2, 5 ;9")).toEqual([2, 5, 9]);
    expect(lireIntervalles(" 4 ")).toEqual([4]);
    expect(lireIntervalles("1 3650")).toEqual([1, 3650]);
    for (const faux of ["", "0, 3", "1, x", "3651", "-1", "1.5", undefined, Array(11).fill(1).join(",")])
      expect(lireIntervalles(faux)).toEqual([1, 3, 7, 16, 35]);
    expect(lireIntervalles(Array(10).fill(1).join(","))).toHaveLength(10);
  });

  it("une bonne réponse espace, une erreur ramène au début", () => {
    const un = reviser(undefined, true, "2026-01-01", I);
    expect(un).toEqual({ boite: 2, prochaine: "2026-01-04", essais: 1, reussis: 1, su: true });
    const deux = reviser(un, true, "2026-01-04", I);
    expect(deux).toEqual({ boite: 3, prochaine: "2026-01-11", essais: 2, reussis: 2, su: true });
    // La dernière boîte ne se dépasse pas.
    expect(reviser(deux, true, "2026-01-11", I)).toEqual({ boite: 3, prochaine: "2026-01-18", essais: 3, reussis: 3, su: true });
    expect(reviser(deux, false, "2026-01-11", I)).toEqual({ boite: 1, prochaine: "2026-01-12", essais: 3, reussis: 2, su: false });
    expect(reviser(undefined, false, "2026-01-01", I)).toEqual({ boite: 1, prochaine: "2026-01-02", essais: 1, reussis: 0, su: false });
    // Un seul intervalle, puis moins de boîtes qu'avant : on reste dans la dernière.
    expect(reviser(undefined, true, "2026-01-01", [4])).toMatchObject({ boite: 1, prochaine: "2026-01-05" });
    expect(reviser({ ...deux, boite: 9 }, true, "2026-01-01", I)).toMatchObject({ boite: 3 });
  });

  const r = (boite: number, prochaine: string, su = true): Revision => ({ boite, prochaine, essais: 1, reussis: 1, su });

  it("montre d'abord ce qui attend depuis le plus longtemps, puis le neuf", () => {
    const cartes = [
      { id: "neuve" },
      { id: "plus-tard", revision: r(2, "2026-01-11") },
      { id: "hier", revision: r(2, "2026-01-09") },
      { id: "avant", revision: r(1, "2026-01-02") },
      { id: "du-jour", revision: r(1, "2026-01-10") },
      { id: "neuve2" },
    ];
    expect(trier(cartes, "2026-01-10").map((c) => c.id)).toEqual(["avant", "hier", "du-jour", "neuve", "neuve2"]);
  });

  it("fait le bilan : ce qui attend, ce qui est acquis, la prochaine fois", () => {
    expect(bilan([], "2026-01-10", I)).toEqual({ aRevoir: 0, enCours: 0, acquises: 0, prochaine: null });
    expect(
      bilan(
        [
          { id: "a" },
          { id: "b", revision: r(1, "2026-01-10") },
          { id: "c", revision: r(2, "2026-01-13") },
          { id: "d", revision: r(3, "2026-01-12") },
          { id: "e", revision: r(3, "2026-01-01") },
          { id: "f", revision: r(3, "2026-01-20", false) },
          { id: "g", revision: r(1, "2026-01-14") },
        ],
        "2026-01-10",
        I,
      ),
    ).toEqual({ aRevoir: 3, enCours: 3, acquises: 1, prochaine: "2026-01-12" });
  });
});

describe("la calibration", () => {
  it("le score de Brier : 0 quand on voit juste, 100 quand on est sûr et qu'on a tort", () => {
    expect(score([])).toBeNull();
    expect(score(paris(100, 1, 3))).toBe(0);
    expect(score(paris(100, 0, 3))).toBe(100);
    expect(score(paris(50, 1, 1))).toBe(25);
    expect(score([...paris(80, 1, 1), ...paris(80, 0, 1)])).toBe(34);
    expect(score(paris(50, 0.5, 2))).toBe(0);
  });

  it("compare ce qu'on annonce à ce qui arrive, par tranche", () => {
    expect([0, 19, 20, 59, 60, 80, 99, 100].map(trancheDe)).toEqual([0, 0, 1, 2, 3, 4, 4, 4]);
    expect(tranches([...paris(90, 1, 1), ...paris(80, 0, 1), ...paris(10, 0, 2)])).toEqual([
      { de: 0, a: 20, n: 2, annonce: 10, juste: 0 },
      { de: 80, a: 100, n: 2, annonce: 85, juste: 50 },
    ]);
    expect(tranches([])).toEqual([]);
  });

  it("suit le score au fil des paris, sur les derniers", () => {
    const l = [...paris(100, 0, 2), ...paris(100, 1, 2)];
    expect(suivi(l, 2)).toEqual([100, 100, 50, 0]);
    expect(suivi(l, 10)).toEqual([100, 100, 67, 50]);
    expect(suivi([], 2)).toEqual([]);
  });

  it("dit en une phrase ce qu'il faut en retenir, avec assez de paris", () => {
    expect(verdict([])).toBe("Encore 5 prédictions jugées, et tu verras si ta confiance est bien placée.");
    expect(verdict(paris(80, 1, 4))).toBe("Encore 1 prédiction jugée, et tu verras si ta confiance est bien placée.");
    expect(verdict([...paris(90, 1, 2), ...paris(90, 0, 3)])).toBe("Trop sûr : tu annonces 90 % en moyenne, tu as raison 40 % du temps.");
    expect(verdict([...paris(40, 1, 4), ...paris(40, 0, 1)])).toBe("Trop prudent : tu annonces 40 % en moyenne, tu as raison 80 % du temps.");
    expect(verdict([...paris(70, 1, 3), ...paris(70, 0, 2)])).toBe("Bien placée : tu annonces 70 % en moyenne, tu as raison 60 % du temps.");
    // Dix points d'écart, c'est encore bien placé ; onze, non.
    expect(verdict([...paris(71, 1, 3), ...paris(71, 0, 2)])).toContain("Trop sûr");
    expect(verdict([...paris(50, 1, 3), ...paris(50, 0, 2)])).toContain("Bien placée");
    expect(verdict([...paris(49, 1, 3), ...paris(49, 0, 2)])).toContain("Trop prudent");
  });
});

describe("le code dans un texte", () => {
  it("sépare ce qui est entre accents graves", () => {
    expect(morceaux("Que rend `f(2)` ici ?")).toEqual([
      { texte: "Que rend ", code: false },
      { texte: "f(2)", code: true },
      { texte: " ici ?", code: false },
    ]);
    expect(morceaux("`a` `b`")).toEqual([
      { texte: "a", code: true },
      { texte: " ", code: false },
      { texte: "b", code: true },
    ]);
    expect(morceaux("un ` seul")).toEqual([{ texte: "un ` seul", code: false }]);
    expect(morceaux("")).toEqual([]);
  });
});

describe("le clavier pendant qu'une carte se redessine", () => {
  const zone = document.createElement("div");
  const montrer = (html: string) => () => void (zone.innerHTML = html);
  const actif = () => (zone.contains(document.activeElement) ? document.activeElement!.outerHTML : null);
  const depart = (html: string, choisir: string) => {
    document.body.replaceChildren(zone);
    montrer(html)();
    zone.querySelector<HTMLElement>(choisir)!.focus();
  };

  it("reste dans le champ, au même endroit du texte", () => {
    const html = '<textarea id="a">bonjour</textarea><textarea id="b">salut</textarea>';
    depart(html, "#b");
    zone.querySelector<HTMLTextAreaElement>("#b")!.setSelectionRange(1, 3);
    garderFocus(zone, montrer(html));
    const champ = document.activeElement as HTMLTextAreaElement;
    expect([champ.id, champ.selectionStart, champ.selectionEnd]).toEqual(["b", 1, 3]);
    // Un curseur n'a pas de texte.
    depart('<input type="range" id="r">', "#r");
    garderFocus(zone, montrer('<input type="range" id="r">'));
    expect(document.activeElement!.id).toBe("r");
  });

  it("reste sur le même bouton, même déplacé, sinon à sa place", () => {
    depart("<button>A</button><button>X</button><button>X</button>", "button:nth-child(3)");
    garderFocus(zone, montrer("<p></p><button>X</button><button>X</button><button>A</button>"));
    expect(zone.querySelectorAll("button")[1]).toBe(document.activeElement);
    garderFocus(zone, montrer('<button class="un">X</button><button>B</button>'));
    expect(actif()).toBe('<button class="un">X</button>');
    depart("<button>A</button><button>B</button><button>C</button>", "button:nth-child(2)");
    garderFocus(zone, montrer("<button>D</button><button>E</button>"));
    expect(actif()).toBe("<button>E</button>");
    garderFocus(zone, montrer("<button>F</button>"));
    expect(actif()).toBe("<button>F</button>");
    garderFocus(zone, montrer("<p>rien</p>"));
    expect(actif()).toBeNull();
  });

  it("ne prend pas la main si elle est ailleurs, ni si rien n'a bougé", () => {
    depart('<button id="a">A</button><button id="b">B</button>', "#b");
    garderFocus(zone, () => {});
    expect(document.activeElement!.id).toBe("b");
    (document.activeElement as HTMLElement).blur();
    garderFocus(zone, montrer("<button>A</button>"));
    expect(actif()).toBeNull();
  });

  it("retrouve un champ à son nom, où qu'il soit passé", () => {
    depart('<button id="a">A</button><button id="b">B</button>', "#b");
    garderFocus(zone, montrer('<button id="b">Suite</button><button id="c">B</button>'));
    expect(document.activeElement!.id).toBe("b");
    // Plus rien à prendre : personne n'a la main.
    garderFocus(zone, montrer(""));
    expect(actif()).toBeNull();
  });

  it("ne prend pas un champ pour un bouton de même texte", () => {
    depart("<textarea>X</textarea><button>X</button>", "button");
    garderFocus(zone, montrer("<textarea>X</textarea><p></p><button>Y</button><button>X</button>"));
    expect(actif()).toBe("<button>X</button>");
  });

  it("ne vole pas la main au même nom, hors de la zone", () => {
    const dehors = Object.assign(document.createElement("button"), { id: "a" });
    document.body.replaceChildren(dehors, zone);
    dehors.focus();
    garderFocus(zone, montrer('<button id="a">A</button>'));
    expect(document.activeElement).toBe(dehors);
  });

  it("ne vole pas la main à un bouton pareil, hors de la zone", () => {
    const dehors = Object.assign(document.createElement("button"), { textContent: "A" });
    document.body.replaceChildren(dehors, zone);
    montrer("")();
    dehors.focus();
    garderFocus(zone, montrer("<button>A</button>"));
    expect(document.activeElement).toBe(dehors);
  });

  it("garde la main sur l'élément resté en place, même si un pareil arrive avant lui", () => {
    depart("<button>X</button>", "button");
    const garde = document.activeElement;
    garderFocus(zone, () => zone.prepend(Object.assign(document.createElement("button"), { textContent: "X" })));
    expect(document.activeElement).toBe(garde);
  });

  it("ne reporte la sélection que sur le champ du même nom", () => {
    const choisi = () => {
      zone.querySelector("textarea")!.setSelectionRange(1, 3);
    };
    const lu = () => {
      const c = document.activeElement as HTMLTextAreaElement;
      return [c.selectionStart, c.selectionEnd];
    };
    depart("<textarea>bonjour</textarea>", "textarea");
    choisi();
    garderFocus(zone, montrer("<textarea>bonjour</textarea>"));
    expect(lu()).not.toEqual([1, 3]);
    depart('<textarea id="a">bonjour</textarea>', "textarea");
    choisi();
    garderFocus(zone, montrer('<textarea id="z">bonjour</textarea>'));
    expect(document.activeElement!.id).toBe("z");
    expect(lu()).not.toEqual([1, 3]);
    // Le champ devenu bouton : il prend la main, sans sélection à reprendre.
    depart('<textarea id="a">bonjour</textarea>', "textarea");
    garderFocus(zone, montrer("<button>Modifier</button>"));
    expect(actif()).toBe("<button>Modifier</button>");
  });
});
