// La minicarte (docs/reperes.md § 2) : tout le canevas en petit, et ce que la
// vue en montre.

import type { Boite, Camera, Point } from "./gestes";
import { autour } from "./place";

/** Sa taille à l'écran, en pixels. */
export const TAILLE = { w: 208, h: 136 };
/** Ce qui reste autour du contenu, en part de sa taille. */
const MARGE = 0.04;

/** Rien à aller chercher ailleurs : tout est dans la vue. */
export const toutTient = (boites: Boite[], vue: Boite) =>
  boites.every((b) => b.x >= vue.x && b.y >= vue.y && b.x + b.w <= vue.x + vue.w && b.y + b.h <= vue.y + vue.h);

/** La part du canevas que montre la minicarte : le contenu et la vue, aux
 * proportions de la minicarte. */
export function bornes(boites: Boite[], vue: Boite): Boite {
  const b = autour([...boites, vue]);
  const marge = MARGE * Math.max(b.w, b.h);
  const [w, h] = [b.w + 2 * marge, b.h + 2 * marge];
  const echelle = Math.max(w / TAILLE.w, h / TAILLE.h);
  const [lw, lh] = [echelle * TAILLE.w, echelle * TAILLE.h];
  return { x: b.x + (b.w - lw) / 2, y: b.y + (b.h - lh) / 2, w: lw, h: lh };
}

/** Le tracé de ces boîtes : un seul chemin, quel que soit leur nombre. */
export const tracer = (boites: Boite[]): string =>
  boites.map((b) => `M${Math.round(b.x)} ${Math.round(b.y)}h${Math.round(b.w)}v${Math.round(b.h)}h${-Math.round(b.w)}z`).join("");

/** Le point du canevas sous (x, y), pixels de la minicarte. */
export const versMonde = (b: Boite, x: number, y: number): Point => ({
  x: b.x + (x * b.w) / TAILLE.w,
  y: b.y + (y * b.h) / TAILLE.h,
});

/** La caméra qui met `p` au milieu d'une vue de `largeur` par `hauteur`. */
export const centrer = (c: Camera, p: Point, largeur: number, hauteur: number): Camera => ({
  z: c.z,
  x: largeur / 2 - p.x * c.z,
  y: hauteur / 2 - p.y * c.z,
});

/** Ce que pousse une flèche, en part de la vue. */
const PAS = 0.2;

/** Le milieu de la vue après une flèche ; `null` : une autre touche. */
export function pousser(vue: Boite, touche: string): Point | null {
  const pas = { ArrowLeft: [-PAS, 0], ArrowRight: [PAS, 0], ArrowUp: [0, -PAS], ArrowDown: [0, PAS] }[touche];
  return pas ? { x: vue.x + vue.w * (0.5 + pas[0]), y: vue.y + vue.h * (0.5 + pas[1]) } : null;
}
