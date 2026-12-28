// Les cadres du canevas (docs/reperes.md § 3) : mêmes règles que
// `binome_core::cadres`. Un élément appartient à un cadre par son champ
// `cadre` ; un champ qui ne mène plus à un cadre du même canevas ne compte pas.

import type { LoroDoc, LoroMap } from "loro-crdt";

import type { Boite } from "./gestes";
import { autour, chevauche } from "./place";
import { type ElementJSON, createElement, moveElement, resizeElement } from "./schema";

/** La hauteur du titre d'un cadre : tout ce qu'il montre une fois plié. */
export const TETE = 44;
/** Ce qui reste entre le bord d'un cadre et ce qu'il contient. */
export const MARGE = 24;
/** La taille d'un cadre vide. */
export const VIDE = { w: 480, h: 320 };

export type Elements = Record<string, ElementJSON>;

export const estCadre = (e: Pick<ElementJSON, "kind"> | undefined) => e?.kind === "cadre";

/** Le cadre où est cet élément, s'il existe encore sur le même canevas. */
export function cadreDe(elements: Elements, id: string): string | null {
  const e = elements[id];
  const c = e?.cadre === undefined ? undefined : elements[e.cadre];
  return estCadre(c) && !estCadre(e) && c!.canvas === e.canvas ? e.cadre! : null;
}

/** Ce que contient un cadre. */
export const membres = (elements: Elements, id: string): string[] =>
  estCadre(elements[id]) ? Object.keys(elements).filter((m) => cadreDe(elements, m) === id) : [];

/** Ces éléments, avec le contenu des cadres parmi eux. */
export const avecContenu = (elements: Elements, ids: string[]): string[] => [
  ...new Set(ids.flatMap((id) => [id, ...membres(elements, id)])),
];

/** Dans un cadre plié : vivant, mais il ne s'affiche pas. */
export function cachee(elements: Elements, id: string): boolean {
  const c = cadreDe(elements, id);
  return c !== null && !!elements[c].plie;
}

/** L'élément à montrer pour celui-ci : lui, ou le cadre plié qui le cache. */
export const montrable = (elements: Elements, id: string): string =>
  cachee(elements, id) ? cadreDe(elements, id)! : id;

/** La place qu'un élément prend à l'écran : plié, un cadre n'a que son titre. */
export const boiteDe = ({ x, y, w, h, kind, plie }: ElementJSON): Boite => ({
  x,
  y,
  w,
  h: kind === "cadre" && plie ? TETE : h,
});

const contient = (c: Boite, x: number, y: number) => x >= c.x && x < c.x + c.w && y >= c.y && y < c.y + c.h;

/** Le cadre où tombe un élément : le sien s'il y est encore, sinon celui de
 * devant parmi ceux, dépliés, qui contiennent son centre. */
export function sous(elements: Elements, id: string): string | null {
  const e = elements[id];
  if (estCadre(e)) return null;
  const [x, y] = [e.x + e.w / 2, e.y + e.h / 2];
  const sien = cadreDe(elements, id);
  if (sien && contient(elements[sien], x, y)) return sien;
  let devant: string | null = null;
  for (const [c, cadre] of Object.entries(elements)) {
    if (!estCadre(cadre) || cadre.plie || cadre.canvas !== e.canvas || !contient(cadre, x, y)) continue;
    const ecart = devant === null ? 1 : (cadre.z ?? 0) - (elements[devant].z ?? 0);
    // Stryker disable next-line EqualityOperator: deux cadres n'ont jamais le même id.
    if (ecart > 0 || (ecart === 0 && c > devant!)) devant = c;
  }
  return devant;
}

/** Ce que choisit un cadre tiré à la souris : ce qu'il touche ; un cadre,
 * lui, s'il le prend en entier, sinon choisir dedans le prendrait toujours. */
export function pris(elements: Elements, id: string, lasso: Boite): boolean {
  const [e, b] = [elements[id], boiteDe(elements[id])];
  if (!estCadre(e) || e.plie) return chevauche(b, lasso, 0);
  return b.x >= lasso.x && b.y >= lasso.y && b.x + b.w <= lasso.x + lasso.w && b.y + b.h <= lasso.y + lasso.h;
}

/** Ceux qui changent de cadre selon l'endroit où ils tombent : les éléments
 * déplacés, sauf ceux que leur cadre emporte. */
export const libres = (elements: Elements, ids: string[]): string[] =>
  ids.filter((id) => elements[id] && !estCadre(elements[id]) && !ids.includes(cadreDe(elements, id)!));

const lire = (doc: LoroDoc) => doc.getMap("elements").toJSON() as Elements;
const noeud = (doc: LoroDoc, id: string) => doc.getMap("elements").get(id) as LoroMap;

/** Fait entrer un élément dans un cadre, ou l'en sort (`null`). */
function mettre(doc: LoroDoc, id: string, cadre: string | null) {
  const e = noeud(doc, id);
  if ((e.get("cadre") ?? null) === cadre) return;
  if (cadre === null) e.delete("cadre");
  else e.set("cadre", cadre);
}

/** Ces éléments, qu'on vient de poser ou de déplacer, entrent dans le cadre où
 * ils tombent, et sortent de celui qu'ils quittent. */
export function rejoindre(doc: LoroDoc, ids: string[]) {
  const elements = lire(doc);
  for (const id of libres(elements, ids)) mettre(doc, id, sous(elements, id));
}

/** La boîte d'un cadre serré autour de ces boîtes. */
export function serre(boites: Boite[]): Boite {
  const b = autour(boites);
  return { x: b.x - MARGE, y: b.y - TETE - MARGE, w: b.w + 2 * MARGE, h: b.h + TETE + 2 * MARGE };
}

/** Un cadre autour de ces éléments d'un canevas, qui y entrent ; un cadre
 * n'entre pas dans un autre. Sans rien à entourer, aucun cadre. */
export function grouper(doc: LoroDoc, canevas: string, ids: string[]): string | null {
  const elements = lire(doc);
  const dedans = ids.filter((id) => elements[id]?.canvas === canevas && !estCadre(elements[id]));
  if (dedans.length === 0) return null;
  const { x, y, w, h } = serre(dedans.map((id) => elements[id]));
  const cadre = createElement(doc, canevas, "cadre", x, y, w, h, "");
  for (const id of dedans) mettre(doc, id, cadre);
  return cadre;
}

/** Serre un cadre autour de son contenu ; vide, il ne change pas. */
export function ajuster(doc: LoroDoc, id: string) {
  const elements = lire(doc);
  const dedans = membres(elements, id);
  if (dedans.length === 0) return;
  const b = serre(dedans.map((m) => elements[m]));
  moveElement(doc, id, b.x, b.y);
  resizeElement(doc, id, b.w, b.h);
}

export function plier(doc: LoroDoc, id: string, plie: boolean) {
  const e = noeud(doc, id);
  if (plie) e.set("plie", true);
  else e.delete("plie");
}

/** Des éléments posés à la main, dans l'ordre où on les lit : ce qui commence
 * dans la moitié haute du premier de la rangée en fait partie, puis de gauche à
 * droite. */
function rangees(elements: Elements, ids: string[]): string[] {
  const place = (id: string) => elements[id];
  const l = [...ids].sort((a, b) => place(a).y - place(b).y || place(a).x - place(b).x);
  const suite: { milieu: number; ids: string[] }[] = [];
  for (const id of l) {
    const { y, h } = boiteDe(place(id));
    const rangee = suite.at(-1);
    if (rangee && y < rangee.milieu) rangee.ids.push(id);
    else suite.push({ milieu: y + h / 2, ids: [id] });
  }
  return suite.flatMap((r) => r.ids.sort((a, b) => place(a).x - place(b).x || place(a).y - place(b).y || a.localeCompare(b)));
}

/** Ces éléments dans l'ordre de lecture, cadre par cadre : un cadre, puis ce
 * qu'il contient. */
export function lecture(elements: Elements, ids: string[]): string[] {
  const tous = new Set(ids);
  const dedans = new Map<string, string[]>();
  const dehors: string[] = [];
  for (const id of ids) {
    const c = cadreDe(elements, id);
    if (c && tous.has(c)) dedans.set(c, [...(dedans.get(c) ?? []), id]);
    else dehors.push(id);
  }
  return rangees(elements, dehors).flatMap((id) => [id, ...rangees(elements, dedans.get(id) ?? [])]);
}
