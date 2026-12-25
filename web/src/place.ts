// Où poser un nouvel élément du canevas : à la place voulue, sinon à côté de ce
// qui l'occupe déjà. Et la caméra qui le montre.

import { type Boite, type Camera, type Point, toutVoir } from "./gestes";

/** L'écart laissé entre deux éléments. */
const ECART = 24;
/** Les voisins autour desquels chercher : au-delà, on ne serait plus à côté. */
const VOISINS = 40;
/** Ce qui reste entre un élément amené dans la vue et son bord. */
const MARGE = 16;

/** Y a-t-il moins de `ecart` entre les deux boîtes ? */
export const chevauche = (a: Boite, b: Boite, ecart: number) =>
  a.x < b.x + b.w + ecart && b.x < a.x + a.w + ecart && a.y < b.y + b.h + ecart && b.y < a.y + a.h + ecart;

const ecarts = (a: Boite, b: Boite) => Math.hypot(a.x + a.w / 2 - b.x - b.w / 2, a.y + a.h / 2 - b.y - b.h / 2);

/** La place libre la plus proche de celle voulue, où rien n'est couvert. */
export function placeLibre(occupees: Boite[], voulue: Boite): Point {
  const libre = (p: Point) => !occupees.some((o) => chevauche({ ...voulue, ...p }, o, ECART));
  if (libre(voulue)) return { x: voulue.x, y: voulue.y };
  // Une place libre au plus près longe toujours un voisin, sur un axe au moins.
  const proches = [...occupees].sort((a, b) => ecarts(a, voulue) - ecarts(b, voulue)).slice(0, VOISINS);
  const xs = [voulue.x, ...proches.flatMap((o) => [o.x - voulue.w - ECART, o.x + o.w + ECART])];
  const ys = [voulue.y, ...proches.flatMap((o) => [o.y - voulue.h - ECART, o.y + o.h + ECART])];
  const loin = (p: Point) => Math.hypot(p.x - voulue.x, p.y - voulue.y);
  const places = xs.flatMap((x) => ys.map((y) => ({ x, y }))).sort((a, b) => loin(a) - loin(b));
  // Rien à côté, au milieu d'un canevas plein : à droite de tout.
  return places.find(libre) ?? { x: Math.max(...occupees.map((o) => o.x + o.w)) + ECART, y: voulue.y };
}

/** Les places de `n` éléments de même taille, posés l'un après l'autre. */
export function placesLibres(occupees: Boite[], premiere: Boite, n: number): Point[] {
  const prises = [...occupees];
  return Array.from({ length: n }, () => {
    const p = placeLibre(prises, premiere);
    prises.push({ ...premiere, ...p });
    return p;
  });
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
