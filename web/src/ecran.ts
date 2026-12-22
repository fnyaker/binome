// La vue étroite (docs/telephone.md) : LE seul endroit qui la définit. Le code
// lit `etroite()` ; les styles, l'attribut `data-vue="etroite"` de <html>.

import { createSignal } from "solid-js";

export const LARGEUR_ETROITE = 760;
/** Un téléphone couché dépasse cette largeur : sa faible hauteur le trahit. */
export const REQUETE_ETROITE = `(max-width: ${LARGEUR_ETROITE}px), (max-height: 500px) and (pointer: coarse)`;
export const REQUETE_DOIGT = "(pointer: coarse)";

const [etroite, setEtroite] = createSignal(false);
const [doigt, setDoigt] = createSignal(false);
/** `doigt` : le pointeur principal est un doigt, sans survol ni double-clic. */
export { doigt, etroite };

type Fenetre = { matchMedia(q: string): { readonly matches: boolean; addEventListener(n: "change", f: () => void): void } };

/** Suit la taille de l'écran ; à appeler une fois, avant le premier affichage. */
export function suivreEcran(w: Fenetre) {
  const suivre = (requete: string, poser: (v: boolean) => void) => {
    const m = w.matchMedia(requete);
    poser(m.matches);
    m.addEventListener("change", () => poser(m.matches));
  };
  suivre(REQUETE_ETROITE, (v) => {
    setEtroite(v);
    if (v) document.documentElement.dataset.vue = "etroite";
    else delete document.documentElement.dataset.vue;
  });
  suivre(REQUETE_DOIGT, setDoigt);
}
