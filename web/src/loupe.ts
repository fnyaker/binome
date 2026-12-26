// L'échelle d'une image ou d'une page dans la carte Fichier (docs/fichier.md § 1).

export type Zoom = number | "page" | "largeur";
export interface Taille {
  w: number;
  h: number;
}

const CRANS = [0.1, 0.25, 0.5, 0.75, 1, 1.25, 1.5, 2, 3, 4, 6, 8];
export const ZOOM_MIN = CRANS[0];
export const ZOOM_MAX = CRANS[CRANS.length - 1];
/** Une échelle ajustée tombe rarement juste sur un cran. */
const PRESQUE = 0.005;

/** L'échelle qui fait tenir `contenu` dans `vue`, sans l'agrandir. */
export function ajuster(contenu: Taille, vue: Taille, zoom: "page" | "largeur"): number {
  const l = vue.w / contenu.w;
  const e = Math.min(1, zoom === "page" ? Math.min(l, vue.h / contenu.h) : l);
  return e > 0 ? e : 1;
}

export const echelleDe = (zoom: Zoom | undefined, contenu: Taille, vue: Taille): number =>
  typeof zoom === "number" ? zoom : ajuster(contenu, vue, zoom ?? "page");

/** Le cran suivant (`sens` 1) ou précédent (-1). */
export const cran = (echelle: number, sens: 1 | -1): number =>
  sens > 0
    ? (CRANS.find((c) => c > echelle + PRESQUE) ?? ZOOM_MAX)
    : (CRANS.findLast((c) => c < echelle - PRESQUE) ?? ZOOM_MIN);

/** Le défilement qui laisse le point `vise` (depuis le bord de la vue) sur le même
 * endroit du contenu, quand celui-ci grandit de `rapport`. */
export const recentrer = (defilement: number, vise: number, rapport: number): number =>
  Math.max(0, (defilement + vise) * rapport - vise);
