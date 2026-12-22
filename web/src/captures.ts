// Images jointes et captures d'écran : règles pures (voir docs/captures.md).
// La page retouche et réduit l'image avant l'envoi ; le moteur revérifie tout.

import type { Harness, PlaceDepot, Settings } from "./api";
import { type Mentionable, mentionsIn } from "./chat";
import { COMMANDES_BINOME } from "./contexte";

/** Les types qui se joignent (le moteur les reconnaît par leur contenu). */
const TYPES = ["image/png", "image/jpeg", "image/gif", "image/webp"];

// ---- Joindre ---------------------------------------------------------------

/** Les fichiers à joindre parmi ceux collés, déposés ou choisis, quand il
 * reste `libres` places sur `max`, et ce qu'il faut dire des autres. */
export function trier<F extends { name: string; type: string }>(
  fichiers: F[],
  libres: number,
  max: number,
): { prises: F[]; avis: string | null } {
  const images = fichiers.filter((f) => TYPES.includes(f.type));
  const autres = fichiers.filter((f) => !TYPES.includes(f.type)).map((f) => f.name || "fichier sans nom");
  const prises = images.slice(0, Math.max(0, libres));
  const avis: string[] = [];
  if (autres.length > 0) {
    avis.push(`Pas joint : ${autres.join(", ")}. Seules les images PNG, JPEG, GIF et WebP se joignent.`);
  }
  if (prises.length < images.length) {
    avis.push(
      `${max} image${max > 1 ? "s" : ""} au plus par message (réglage « Images par message ») : le reste n'est pas joint.`,
    );
  }
  return { prises, avis: avis.join(" ") || null };
}

/** Un réencodage à essayer. */
export interface Tentative {
  type: "image/png" | "image/jpeg";
  echelle: number;
}

/** Les réencodages à essayer, du plus fidèle au plus léger : une photo reste
 * en JPEG, le reste sans perte ; trop lourd, on réduit. */
export function tentatives(type: string): Tentative[] {
  const jpeg = [1, 0.5, 0.25].map((echelle): Tentative => ({ type: "image/jpeg", echelle }));
  return type === "image/jpeg" ? jpeg : [{ type: "image/png", echelle: 1 }, ...jpeg];
}

/** Le nom d'une image réencodée : son extension dit son vrai type. */
export function nomSortie(nom: string, type: Tentative["type"]): string {
  const base = nom.replace(/\.[^.]*$/, "") || "image";
  return `${base}.${type === "image/png" ? "png" : "jpg"}`;
}

// ---- Retoucher -------------------------------------------------------------

export interface Point {
  x: number;
  y: number;
}

/** Un cadre en pixels de l'image. */
export interface Cadre extends Point {
  w: number;
  h: number;
}

/** Un point de l'écran, en pixels de l'image montrée dans `vue`. */
export const versImage = (
  x: number,
  y: number,
  vue: { left: number; top: number; width: number; height: number },
  largeur: number,
  hauteur: number,
): Point => ({ x: ((x - vue.left) * largeur) / vue.width, y: ((y - vue.top) * hauteur) / vue.height });

/** Plus petit, c'est un clic. */
const CADRE_MIN = 4;

/** Le cadre entre deux points, dans l'image ; trop petit : aucun. */
export function cadre(a: Point, b: Point, largeur: number, hauteur: number): Cadre | null {
  const dans = (v: number, max: number) => Math.min(max, Math.max(0, v));
  const x = Math.floor(dans(Math.min(a.x, b.x), largeur));
  const y = Math.floor(dans(Math.min(a.y, b.y), hauteur));
  const w = Math.ceil(dans(Math.max(a.x, b.x), largeur)) - x;
  const h = Math.ceil(dans(Math.max(a.y, b.y), hauteur)) - y;
  return w >= CADRE_MIN && h >= CADRE_MIN ? { x, y, w, h } : null;
}

/** Côté minimal d'un pavé de flou, en pixels. */
export const BLOC_FLOU = 32;
/** Pas des couleurs d'un pavé. */
const NIVEAU = 32;

/** Coupe `[debut, debut + taille[` en parts d'au moins `bloc` (une seule sinon). */
function parts(debut: number, taille: number, bloc: number): [number, number][] {
  const n = Math.max(1, Math.floor(taille / bloc));
  const borne = (i: number) => debut + Math.round((i * taille) / n);
  return Array.from({ length: n }, (_, i) => [borne(i), borne(i + 1)]);
}

/** Floute une zone **sans retour** : de gros pavés unis (la moitié du petit
 * côté, au moins `BLOC_FLOU`), aux couleurs arrondies, remplacent les pixels.
 * Un flou doux se laisse deviner ; pas ces quelques couleurs. */
export function mosaique(pixels: Uint8ClampedArray, largeur: number, zone: Cadre): void {
  const bloc = Math.max(BLOC_FLOU, Math.floor(Math.min(zone.w, zone.h) / 2));
  for (const [y0, y1] of parts(zone.y, zone.h, bloc)) {
    for (const [x0, x1] of parts(zone.x, zone.w, bloc)) {
      const indices: number[] = [];
      for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) indices.push((y * largeur + x) * 4);
      for (const canal of [0, 1, 2]) {
        const somme = indices.reduce((s, i) => s + pixels[i + canal], 0);
        const niveau = Math.min(7, Math.round(somme / indices.length / NIVEAU)) * NIVEAU;
        for (const i of indices) pixels[i + canal] = niveau;
      }
      for (const i of indices) pixels[i + 3] = 255;
    }
  }
}

// ---- Clip ------------------------------------------------------------------

/** Regards par seconde pendant un clip. */
const CADENCE = 4;
/** Écart de gris à partir duquel une case a changé. */
const ECART_CASE = 16;
/** Part des cases changées à partir de laquelle l'écran a changé. */
const SEUIL = 1 / 200;

/** Le nombre de regards d'un clip de `secondes`. */
export const pasDuClip = (secondes: number): number => secondes * CADENCE;

/** Le résumé d'une image réduite : le gris de chaque case. */
export function signature(rgba: Uint8ClampedArray): number[] {
  return Array.from({ length: rgba.length / 4 }, (_, i) => (rgba[i * 4] + rgba[i * 4 + 1] + rgba[i * 4 + 2]) / 3);
}

/** Part des cases qui diffèrent entre deux images. */
const ecart = (a: number[], b: number[]): number =>
  a.filter((v, i) => Math.abs(v - b[i]) > ECART_CASE).length / a.length;

/** L'écran a-t-il changé entre ces deux images ? */
export const aChange = (a: number[], b: number[]): boolean => ecart(a, b) >= SEUIL;

/** Les rangs des images clés : la première, puis celles où l'écran a changé
 * depuis la dernière gardée. Au-delà de `max` (au moins 2) : la première, la
 * dernière, et les plus grands changements entre elles. */
export function imagesCles(signatures: number[][], max: number): number[] {
  if (signatures.length === 0) return [];
  const cles = [{ rang: 0, ecart: 0 }];
  signatures.forEach((s, rang) => {
    const e = ecart(signatures[cles[cles.length - 1].rang], s);
    if (e >= SEUIL) cles.push({ rang, ecart: e });
  });
  // Stryker disable next-line EqualityOperator: à égalité, la suite garde aussi toutes les images.
  if (cles.length <= max) return cles.map((c) => c.rang);
  const milieu = cles
    .slice(1, -1)
    .sort((a, b) => b.ecart - a.ecart)
    .slice(0, max - 2);
  return [cles[0], ...milieu, cles[cles.length - 1]].map((c) => c.rang).sort((a, b) => a - b);
}

// ---- Agents qui lisent les images ------------------------------------------

/** L'agent lit-il les images ? Sa session le dit ; sans session, ce que son
 * harness a annoncé à la détection ; sinon `null` : on ne sait pas. */
export function imagesSelonHarness(
  session: boolean | null | undefined,
  harness: string,
  harnesses: Harness[] | undefined,
): boolean | null {
  if (session != null) return session;
  const statut = harnesses?.find((h) => h.id === harness)?.status;
  if (statut?.state !== "ready") return null;
  const capacites = statut.handshake.capabilities as { promptCapabilities?: { image?: boolean } } | null;
  return capacites?.promptCapabilities?.image === true;
}

/** Ce que deviendront les images d'un message. */
export interface Lecture {
  refusent: Mentionable[];
  inconnus: Mentionable[];
  /** Quand un destinataire refuse : les agents qui les lisent. */
  proposes: Mentionable[];
}

export function lecture(
  destinataires: Mentionable[],
  tous: Mentionable[],
  lit: (agentId: string) => boolean | null,
): Lecture {
  const refusent = destinataires.filter((a) => lit(a.id) === false);
  return {
    refusent,
    inconnus: destinataires.filter((a) => lit(a.id) === null),
    proposes: refusent.length > 0 ? tous.filter((a) => lit(a.id) === true) : [],
  };
}

/** « A, B et C ». */
export function aPlat(agents: Mentionable[]): string {
  const noms = agents.map((a) => a.name);
  return noms.length < 2 ? (noms[0] ?? "") : `${noms.slice(0, -1).join(", ")} et ${noms[noms.length - 1]}`;
}

/** Ce qu'il faut dire avant l'envoi ; rien si tous lisent les images. */
export function texteLecture(l: Lecture): string | null {
  const s = l.refusent.length > 1;
  if (l.refusent.length > 0) {
    return `${aPlat(l.refusent)} ${s ? "ne lisent pas les images : ils n'auraient" : "ne lit pas les images : il n'aurait"} que le texte.`;
  }
  if (l.inconnus.length === 0) return null;
  const lisent = l.inconnus.length > 1 ? "lisent" : "lit";
  return `On ne sait pas encore si ${aPlat(l.inconnus)} ${lisent} les images : sinon, le fil le dira.`;
}

/** Le texte sans ses mentions. */
function sansMentions(texte: string, agents: Mentionable[]): string {
  let reste = "";
  let fin = 0;
  for (const m of mentionsIn(texte, agents)) {
    reste += texte.slice(fin, m.start);
    fin = m.end;
  }
  return (reste + texte.slice(fin)).replace(/ {2,}/g, " ").trim();
}

/** Le même message, pour le seul agent `nom`. */
export const adresser = (texte: string, agents: Mentionable[], nom: string): string =>
  `@${nom} ${sansMentions(texte, agents)}`.trim();

/** Le message est-il une commande de Binome (`/vider`…) ? Elle ne transmet
 * pas d'image : on les garde pour le message suivant. */
export function estCommandeBinome(texte: string, agents: Mentionable[]): boolean {
  const mot = sansMentions(texte, agents).split(/\s/)[0];
  return COMMANDES_BINOME.some((c) => mot.toLowerCase().replace("ê", "e") === `/${c.name}`);
}

// ---- Canevas, réglages -----------------------------------------------------

/** Écart entre une image posée et ce qui est déjà dans le canevas. */
const MARGE = 32;

/** Une place à droite de tout ce que contient le canevas. */
export function placeLibre(
  elements: { canvas: string; x: number; y: number; w: number }[],
  canevas: string,
): PlaceDepot {
  const la = elements.filter((e) => e.canvas === canevas);
  if (la.length === 0) return { canevas, x: 0, y: 0 };
  return {
    canevas,
    x: Math.max(...la.map((e) => e.x + e.w)) + MARGE,
    y: Math.min(...la.map((e) => e.y)),
  };
}

/** Bornes des réglages, miroir de `binome_store::heritage`. */
export const BORNES_IMAGES = {
  imageMaxMb: [1, 20],
  imageMaxCount: [1, 20],
  clipSeconds: [1, 30],
  clipFrames: [2, 20],
} as const satisfies Partial<Record<keyof Settings, readonly [number, number]>>;

export type ReglageImages = keyof typeof BORNES_IMAGES;

/** La valeur saisie, entière et dans les bornes ; `null` si elle est vide. */
export function bornerImages(cle: ReglageImages, valeur: number): number | null {
  if (!Number.isFinite(valeur)) return null;
  const [min, max] = BORNES_IMAGES[cle];
  return Math.min(max, Math.max(min, Math.floor(valeur)));
}
