// Le bouton retour du navigateur, sur téléphone : il ferme ce qui est ouvert
// par-dessus la page (une fenêtre, puis la rubrique qu'elle montre), une chose
// à la fois. Chacune a son entrée d'historique. Voir aussi couche.ts, pour ce
// qu'un projet ouvre par-dessus sa vue.

type Fenetre = Pick<Window, "addEventListener"> & { history: Pick<History, "state" | "pushState" | "replaceState" | "go"> };

interface Ouverte {
  surRetour: () => void;
  /** La page l'a retirée sans passer par l'historique. */
  retiree: boolean;
}

export interface Retour {
  /** Le bouton Fermer : revient en arrière, ce qui appelle `surRetour`. */
  fermer: () => void;
  /** Elle n'est plus à l'écran : son entrée d'historique disparaît. */
  retirer: () => void;
}

export function creerRetours(w: Fenetre) {
  const h = w.history;
  const pile: Ouverte[] = [];
  // Un retour demandé n'arrive qu'un peu plus tard.
  let enRoute = false;
  const reculer = (n: number) => {
    enRoute = true;
    h.go(-n);
  };
  // Page rechargée : rien n'est ouvert.
  // Stryker disable next-line StringLiteral: les navigateurs ignorent ce titre
  if (h.state?.retours) h.replaceState({ ...h.state, retours: 0 }, "");
  w.addEventListener("popstate", () => {
    enRoute = false;
    const reste = h.state?.retours ?? 0;
    // « Avancer » vers ce qui est fermé ne le rouvre pas : on n'y reste pas.
    if (reste > pile.length) return reculer(reste - pile.length);
    while (pile.length > reste) {
      const o = pile.pop()!;
      if (!o.retiree) o.surRetour();
    }
  });
  const nettoyer = () => {
    // Tout ce qui est retiré au-dessus de la dernière chose ouverte.
    const n = pile.length - 1 - pile.findLastIndex((o) => !o.retiree);
    if (enRoute || n === 0) return;
    // La page est déjà ailleurs (un autre projet) : revenir l'y ramènerait.
    if (h.state?.retours !== pile.length) pile.length = 0;
    else reculer(n);
  };
  return {
    /** `ensuite`, quand la fenêtre qui vient de se fermer a quitté l'historique :
     * un retour demandé avant se mêlerait au sien. */
    apres(ensuite: () => void) {
      setTimeout(() => (enRoute ? w.addEventListener("popstate", ensuite, { once: true }) : ensuite()));
    },
    /** Fait `agir`, tout de suite, ou dès que la fenêtre retirée a rendu son
     * entrée : reculer avant ne ferait que la rendre à sa place. */
    quandCalme(agir: () => void) {
      nettoyer();
      if (enRoute) w.addEventListener("popstate", agir, { once: true });
      else agir();
    },
    /** Quelque chose s'ouvre ; `surRetour` le ferme pour de bon. */
    ouvrir(surRetour: () => void): Retour {
      const o: Ouverte = { surRetour, retiree: false };
      // Une fenêtre qui en remplace une autre reprend son entrée.
      if (pile.at(-1)?.retiree) pile[pile.length - 1] = o;
      else {
        pile.push(o);
        // Stryker disable next-line StringLiteral: les navigateurs ignorent ce titre
        h.pushState({ ...h.state, retours: pile.length }, "");
      }
      return {
        fermer() {
          const i = pile.indexOf(o);
          // Son entrée a déjà servi, mais elle est restée ouverte.
          if (i < 0) surRetour();
          else if (!enRoute) reculer(pile.length - i);
        },
        retirer() {
          o.retiree = true;
          setTimeout(nettoyer);
        },
      };
    },
  };
}

export const retours = creerRetours(window);
