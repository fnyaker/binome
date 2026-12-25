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

export function creerCouches(w: Fenetre) {
  const h = w.history;
  const [courante, setCourante] = createSignal<Couche | null>(null);
  // Page rechargée : on repart de la vue, sans rien d'ouvert.
  if (h.state?.couche) h.replaceState(null, "");
  const surRetour = () => setCourante(h.state?.couche ?? null);
  w.addEventListener("popstate", surRetour);
  return {
    courante,
    /** Ouvre, à la place de ce qui l'est déjà. */
    ouvrir(couche: Couche) {
      if (courante()) h.replaceState({ couche }, "");
      else h.pushState({ couche }, "");
      setCourante(couche);
    },
    /** `ensuite` attend que l'historique soit revenu : une fenêtre qui
     * s'ouvrirait avant y prendrait l'entrée qui part. */
    fermer(ensuite: () => void = () => {}) {
      if (!courante()) return ensuite();
      w.addEventListener("popstate", ensuite, { once: true });
      h.back();
    },
    arreter: () => w.removeEventListener("popstate", surRetour),
  };
}
