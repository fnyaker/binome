// Où poser un élément du canevas : une place libre près de ce que l'humain
// regarde, et la vue qui la montre.

import { type Boite, type Camera, type Point, toutVoir } from "./gestes";

/** Le pas des places essayées ; deux éléments posés gardent au moins cet écart. */
export const PAS = 20;
/** L'écart entre un élément montré et le bord de la vue, en pixels d'écran. */
const BORD = 24;

/** Deux boîtes sont à moins de `ecart` l'une de l'autre. */
export const seTouchent = (a: Boite, b: Boite, ecart = 0) =>
  a.x < b.x + b.w + ecart && b.x < a.x + a.w + ecart && a.y < b.y + b.h + ecart && b.y < a.y + a.h + ecart;

/** La part du canevas que montre une vue de `largeur` par `hauteur` pixels. */
export const boiteVue = (c: Camera, largeur: number, hauteur: number): Boite => ({
  x: -c.x / c.z,
  y: -c.y / c.z,
  w: largeur / c.z,
  h: hauteur / c.z,
});

/** Le milieu d'une boîte. */
export const milieu = (b: Boite): Point => ({ x: b.x + b.w / 2, y: b.y + b.h / 2 });

/** La plus petite boîte autour de toutes. */
export function autour(boites: Boite[]): Boite {
  const x = Math.min(...boites.map((b) => b.x));
  const y = Math.min(...boites.map((b) => b.y));
  return {
    x,
    y,
    w: Math.max(...boites.map((b) => b.x + b.w)) - x,
    h: Math.max(...boites.map((b) => b.y + b.h)) - y,
  };
}

/** Les cases à `r` pas du départ, de la plus proche à la plus lointaine. */
function anneau(r: number): Point[] {
  const cases: Point[] = [];
  for (let i = -r; i <= r; i++) {
    for (let j = -r; j <= r; j += Math.abs(i) === r ? 1 : 2 * r) cases.push({ x: i, y: j });
  }
  // À distance égale : à droite, puis dessous.
  return cases.sort((a, b) => Math.hypot(a.x, a.y) - Math.hypot(b.x, b.y) || b.x - a.x || b.y - a.y);
}

/** La place libre la plus proche de `centre` pour une boîte de `w` par `h` :
 * dans la vue si possible, sinon tout près. */
export function placeLibre(w: number, h: number, boites: Boite[], vue: Boite, centre = milieu(vue)): Point {
  const rang = (v: number) => Math.round(v / PAS) * PAS;
  const depart = { x: rang(centre.x - w / 2), y: rang(centre.y - h / 2) };
  const chercher = (rayon: number, convient: (b: Boite) => boolean) => {
    // Stryker disable next-line EqualityOperator: aucune place de la vue n'est à `rayon` pas tout juste.
    for (let r = 0; r <= rayon; r++) {
      for (const c of anneau(r)) {
        const b = { x: depart.x + c.x * PAS, y: depart.y + c.y * PAS, w, h };
        if (convient(b) && boites.every((a) => !seTouchent(a, b, PAS))) return { x: b.x, y: b.y };
      }
    }
    return null;
  };
  const dansLaVue = (b: Boite) =>
    b.x >= vue.x && b.y >= vue.y && b.x + w <= vue.x + vue.w && b.y + h <= vue.y + vue.h;
  // Les boîtes sont en nombre fini : la seconde recherche aboutit toujours.
  return chercher(Math.ceil(Math.max(vue.w, vue.h) / PAS), dansLaVue) ?? chercher(Infinity, () => true)!;
}

/** La caméra qui montre `b` en entier : la même si elle y est déjà, sinon
 * déplacée juste ce qu'il faut, et reculée si `b` dépasse la vue. */
export function montrer(c: Camera, b: Boite, largeur: number, hauteur: number): Camera {
  const [x, y, w, h] = [b.x * c.z + c.x, b.y * c.z + c.y, b.w * c.z, b.h * c.z];
  if (x >= 0 && y >= 0 && x + w <= largeur && y + h <= hauteur) return c;
  if (w + 2 * BORD > largeur || h + 2 * BORD > hauteur) return toutVoir([b], largeur, hauteur);
  const borner = (p: number, taille: number, vue: number) => Math.min(Math.max(p, BORD), vue - BORD - taille);
  return { z: c.z, x: c.x + borner(x, w, largeur) - x, y: c.y + borner(y, h, hauteur) - y };
}
