// Ce qui s'ouvre par-dessus une vue du téléphone (la carte en plein écran, un
// document, le panneau des projets) : une entrée d'historique, pour que le
// bouton retour du navigateur le ferme au lieu de quitter le projet.

import { createSignal } from "solid-js";

export interface Couche {
  sorte: "carte" | "doc" | "panneau";
  id?: string;
}

type Fenetre = Pick<Window, "addEventListener" | "removeEventListener"> & {
  history: Pick<History, "state" | "pushState" | "replaceState" | "back">;
};

/** `quandCalme` : fait la chose quand aucune fenêtre ne quitte l'historique (retours.ts). */
export function creerCouches(w: Fenetre, quandCalme: (agir: () => void) => void = (agir) => agir()) {
  const h = w.history;
  const [courante, setCourante] = createSignal<Couche | null>(null);
  // Page rechargée : on repart de la vue, sans rien d'ouvert.
  if (h.state?.couche) h.replaceState(null, "");
  // Un retour demandé n'arrive qu'un peu plus tard.
  let enRoute = false;
  const surRetour = () => {
    enRoute = false;
    setCourante(h.state?.couche ?? null);
  };
  w.addEventListener("popstate", surRetour);
  return {
    courante,
    /** Ouvre, à la place de ce qui l'est déjà. */
    ouvrir(couche: Couche) {
      quandCalme(() => {
        if (courante()) h.replaceState({ couche }, "");
        else h.pushState({ couche }, "");
        setCourante(couche);
      });
    },
    /** `ensuite` attend que l'historique soit revenu : une fenêtre qui
     * s'ouvrirait avant y prendrait l'entrée qui part. */
    fermer(ensuite: () => void = () => {}) {
      quandCalme(() => {
        if (!courante()) return ensuite();
        w.addEventListener("popstate", ensuite, { once: true });
        // Deux appuis pressés : reculer deux fois quitterait le projet.
        if (enRoute) return;
        enRoute = true;
        h.back();
      });
    },
    arreter: () => w.removeEventListener("popstate", surRetour),
  };
}
