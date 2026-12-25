// La place des étapes et le tracé des liens dans l'éditeur (docs/flux.md).

import { type Boite, type Camera, type Point, toutVoir } from "../gestes";
import { type Flux, type Noeud, sorties } from "./modele";

/** Comme `binome_flux::modele::TAILLE`. */
export const TAILLE = { w: 220, h: 84 };
const ECART = { x: 80, y: 44 };

export const boiteDe = (n: Point): Boite => ({ x: n.x, y: n.y, ...TAILLE });

/** Le port d'arrivée : au milieu du bord gauche. */
export const arrivee = (n: Point): Point => ({ x: n.x, y: n.y + TAILLE.h / 2 });

/** Le port d'une sortie, sur le bord droit : réparties sur la hauteur. */
export function sortieDe(n: Pick<Noeud, "x" | "y" | "sorte">, sortie: string): Point {
  const l = sorties(n.sorte);
  return { x: n.x + TAILLE.w, y: n.y + (TAILLE.h * (l.indexOf(sortie) + 1)) / (l.length + 1) };
}

/** D'où part un lien, où il arrive, et la hauteur où il passe s'il contourne. */
export interface Trajet {
  a: Point;
  b: Point;
  bas?: number;
}

/** Entre deux points ; un lien qui revient en arrière passe sous les étapes. */
export const tracer = (a: Point, b: Point): Trajet => (b.x < a.x ? { a, b, bas: Math.max(a.y, b.y) + TAILLE.h } : { a, b });

/** Entre deux étapes, en passant sous celles qui sont sur le chemin. */
export function trajet(noeuds: Noeud[], de: Noeud, sortie: string, vers: Noeud): Trajet {
  const t = tracer(sortieDe(de, sortie), arrivee(vers));
  if (t.bas !== undefined) return t;
  const [haut, bas] = [Math.min(t.a.y, t.b.y), Math.max(t.a.y, t.b.y)];
  // Les deux étapes du lien touchent ses bouts sans être sur le chemin.
  const genes = noeuds.filter((n) => n.x + TAILLE.w > t.a.x && n.x < t.b.x && n.y < bas && n.y + TAILLE.h > haut);
  return genes.length > 0 ? { ...t, bas: Math.max(...genes.map((n) => n.y)) + TAILLE.h + ECART.y / 2 } : t;
}

/** Le chemin SVG d'un lien : une courbe qui part à droite et arrive à gauche. */
export function chemin({ a, b, bas }: Trajet): string {
  if (bas === undefined) {
    const d = Math.max(30, (b.x - a.x) / 2);
    return `M${a.x} ${a.y} C${a.x + d} ${a.y} ${b.x - d} ${b.y} ${b.x} ${b.y}`;
  }
  const r = 40;
  // Vers l'avant, il descend entre deux étapes ; en arrière, il se retourne.
  const [descend, remonte] = b.x < a.x ? [a.x, b.x] : [a.x + 2 * r, b.x - 2 * r];
  return `M${a.x} ${a.y} C${a.x + r} ${a.y} ${a.x + r} ${bas} ${descend} ${bas} L${remonte} ${bas} C${b.x - r} ${bas} ${b.x - r} ${b.y} ${b.x} ${b.y}`;
}

/** Le milieu d'un lien : là où se pose de quoi le retirer. */
export const milieu = ({ a, b, bas }: Trajet): Point => ({ x: (a.x + b.x) / 2, y: bas ?? (a.y + b.y) / 2 });

const dedans = (b: Boite, p: Point, marge: number) =>
  p.x >= b.x - marge && p.x <= b.x + b.w + marge && p.y >= b.y - marge && p.y <= b.y + b.h + marge;

/** L'étape sous ce point, à `marge` près ; celle du dessus. */
export function sous(noeuds: Noeud[], p: Point, marge = 0): Noeud | null {
  return noeuds.findLast((n) => dedans(boiteDe(n), p, marge)) ?? null;
}

const gene = (noeuds: Noeud[], p: Point) =>
  noeuds.some((n) => Math.abs(n.x - p.x) < TAILLE.w && Math.abs(n.y - p.y) < TAILLE.h);

/** Une place libre à partir de `p`, en descendant. */
export function libre(noeuds: Noeud[], p: Point): Point {
  const out = { ...p };
  while (gene(noeuds, out)) out.y += TAILLE.h + ECART.y;
  return out;
}

/** Où poser l'étape qui suit cette sortie : à droite, à la hauteur du port. */
export function placeApres(f: Flux, de: Noeud, sortie: string): Point {
  const l = sorties(de.sorte);
  const rang = l.indexOf(sortie) - (l.length - 1) / 2;
  const pas = TAILLE.h + ECART.y;
  // « Ensuite » reste dans l'axe ; « En cas d'échec » passe dessous.
  const dy = l[0] === "sortie" ? l.indexOf(sortie) * pas : rang * pas;
  return libre(f.noeuds, { x: de.x + TAILLE.w + ECART.x, y: Math.round(de.y + dy) });
}

/** Où poser une étape sans lien : à droite de toutes les autres. */
export function placeSeule(f: Flux): Point {
  if (f.noeuds.length === 0) return { x: 0, y: 0 };
  return { x: Math.max(...f.noeuds.map((n) => n.x)) + TAILLE.w + ECART.x, y: Math.min(...f.noeuds.map((n) => n.y)) };
}

/** Un lien peut-il aller de l'une à l'autre ? */
export const peutRelier = (de: Noeud, vers: Noeud): boolean => vers.sorte !== "depart" && de.id !== vers.id;

/** En deçà, on ne lit plus le nom des étapes. */
const LISIBLE = 0.7;
const BORD = 16;

/** La vue de départ : tout le flux s'il reste lisible, sinon son début. */
export function cadre(noeuds: Point[], largeur: number, hauteur: number): Camera {
  const c = toutVoir(noeuds.map(boiteDe), largeur, hauteur);
  if (c.z >= LISIBLE) return c;
  const milieu = (hauteur / 2 - c.y) / c.z;
  return { z: LISIBLE, x: BORD - Math.min(...noeuds.map((n) => n.x)) * LISIBLE, y: hauteur / 2 - milieu * LISIBLE };
}

/** La vue, décalée juste assez pour montrer cette étape en entier. */
export function montrerEtape(c: Camera, n: Point, largeur: number, hauteur: number): Camera {
  const pas = (debut: number, taille: number, place: number) =>
    Math.max(BORD - debut, Math.min(0, place - BORD - debut - taille));
  return {
    ...c,
    x: c.x + pas(n.x * c.z + c.x, TAILLE.w * c.z, largeur),
    y: c.y + pas(n.y * c.z + c.y, TAILLE.h * c.z, hauteur),
  };
}
