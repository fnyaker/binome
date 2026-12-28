// Où poser un nouvel élément du canevas : à la place voulue, sinon à côté de ce
// qui l'occupe déjà, dans la vue tant qu'il y tient. Et la caméra qui le montre.

import { type Boite, CAMERA_DEPART, type Camera, type Point, toutVoir } from "./gestes";

/** L'écart laissé entre deux éléments. */
const ECART = 24;
/** Les voisins autour desquels chercher : au-delà, on ne serait plus à côté. */
const VOISINS = 40;
/** Ce qui reste entre un élément amené dans la vue et son bord. */
const MARGE = 16;

/** Y a-t-il moins de `ecart` entre les deux boîtes ? */
export const chevauche = (a: Boite, b: Boite, ecart: number) =>
  a.x < b.x + b.w + ecart && b.x < a.x + a.w + ecart && a.y < b.y + b.h + ecart && b.y < a.y + a.h + ecart;

/** La part du canevas que montre une vue de `largeur` par `hauteur` pixels. */
export const boiteVue = (c: Camera, largeur: number, hauteur: number): Boite => ({
  x: -c.x / c.z,
  y: -c.y / c.z,
  w: largeur / c.z,
  h: hauteur / c.z,
});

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

/** La vue d'un canevas jamais ouvert ici : à 100 % si tout y tient en entier,
 * sinon tout ce qu'il a. */
export function premiereVue(boites: Boite[], largeur: number, hauteur: number): Camera {
  const v = boiteVue(CAMERA_DEPART, largeur, hauteur);
  const tient = (b: Boite) => b.x >= v.x && b.y >= v.y && b.x + b.w <= v.x + v.w && b.y + b.h <= v.y + v.h;
  return boites.every(tient) ? CAMERA_DEPART : toutVoir(boites, largeur, hauteur);
}

/** La place libre la plus proche de celle voulue, où rien n'est couvert : dans
 * `vue` s'il y en a une, sinon n'importe où. */
export function placeLibre(occupees: Boite[], voulue: Boite, vue: Boite): Point {
  const { w, h } = voulue;
  const libre = (p: Point) => !occupees.some((o) => chevauche({ ...p, w, h }, o, ECART));
  const visible = (p: Point) =>
    p.x >= vue.x && p.y >= vue.y && p.x + w <= vue.x + vue.w && p.y + h <= vue.y + vue.h;
  // Une place libre au plus près longe un voisin ou un bord de la vue, sur un axe au moins.
  const loin = (p: Point) => Math.hypot(p.x - voulue.x, p.y - voulue.y);
  const proches = [...occupees].sort((a, b) => loin(a) - loin(b)).slice(0, VOISINS);
  // À distance égale : à droite, ou dessous. Des voisins alignés donnent les mêmes places.
  const xs = new Set([voulue.x, vue.x, vue.x + vue.w - w, ...proches.flatMap((o) => [o.x + o.w + ECART, o.x - w - ECART])]);
  const ys = new Set([voulue.y, vue.y, vue.y + vue.h - h, ...proches.flatMap((o) => [o.y + o.h + ECART, o.y - h - ECART])]);
  const places = [...xs].flatMap((x) => [...ys].map((y) => ({ x, y }))).sort((a, b) => loin(a) - loin(b));
  return (
    places.find((p) => visible(p) && libre(p)) ??
    places.find(libre) ??
    // Rien à côté, au milieu d'un canevas plein : à droite de tout.
    { x: Math.max(...occupees.map((o) => o.x + o.w)) + ECART, y: voulue.y }
  );
}

/** La caméra qui montre `b` en entier : elle glisse au plus court, et ne recule
 * que si `b` dépasse la vue. `bas` : la hauteur que prennent les commandes. */
export function montrer(cam: Camera, b: Boite, vue: { w: number; h: number; bas: number }): Camera {
  const [w, h] = [vue.w, vue.h - vue.bas];
  if (b.w * cam.z > w - 2 * MARGE || b.h * cam.z > h - 2 * MARGE) return toutVoir([b], w, h);
  const glisser = (c: number, debut: number, taille: number, place: number) =>
    Math.max(MARGE - debut * cam.z, Math.min(c, place - MARGE - (debut + taille) * cam.z));
  return { z: cam.z, x: glisser(cam.x, b.x, b.w, w), y: glisser(cam.y, b.y, b.h, h) };
}
