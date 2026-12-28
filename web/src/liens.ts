// Les liens entre les cartes, dessinés sur le canevas (docs/reperes.md § 4) :
// qui échange avec qui, où passe chaque trait, et ce qui part vers un autre
// canevas. Les règles des échanges sont celles de cartes/echanges.ts.

import { type Elements, montrable } from "./cadres";
import { declares } from "./cartes/echanges";
import type { Boite, Point } from "./gestes";
import { chevauche } from "./place";
import { tr } from "./langues/langue";

/** Au-delà, les traits ne disent plus rien, et le canevas ralentirait. */
export const LIENS_MAX = 400;

/** Deux cartes qui échangent, et sur quels sujets. */
export interface Relation {
  a: string;
  b: string;
  sujets: string[];
}

/** La clé de deux bouts, dans un sens ou dans l'autre. */
export const cleDe = (a: string, b: string) => (a < b ? `${a} ${b}` : `${b} ${a}`);

/** Range une relation par ses bouts : plusieurs sujets font un seul trait. */
function ajouter<T extends { sujets: string[] }>(l: Map<string, T>, cle: string, sujets: string[], neuf: () => T) {
  const r = l.get(cle) ?? neuf();
  r.sujets = [...new Set([...r.sujets, ...sujets])];
  l.set(cle, r);
}

/** Toutes les relations du projet. Ne lit que les canevas et les manifestes :
 * déplacer une carte ne les recalcule pas. */
export function relations(elements: Elements): Relation[] {
  const sujets = new Map<string, { sujet: string; publie: string[]; ecoute: string[] }>();
  for (const [id, e] of Object.entries(elements)) {
    for (const sens of ["publie", "ecoute"] as const) {
      for (const sujet of declares(e, sens).keys()) {
        // Sans « projet/ », un événement reste dans le canevas de la carte.
        const cle = sujet.startsWith("projet/") ? sujet : `${e.canvas} ${sujet}`;
        const s = sujets.get(cle) ?? { sujet, publie: [], ecoute: [] };
        s[sens].push(id);
        sujets.set(cle, s);
      }
    }
  }
  const paires = new Map<string, Relation>();
  for (const { sujet, publie, ecoute } of sujets.values())
    for (const a of publie)
      for (const b of ecoute) if (a !== b) ajouter(paires, cleDe(a, b), [sujet], () => ({ a, b, sujets: [] }));
  return [...paires.values()];
}

/** Un trait du canevas ouvert ; `choisi` : il touche un élément choisi. */
export interface Fil extends Relation {
  cle: string;
  choisi: boolean;
}

/** Ce qu'un élément choisi échange avec un autre canevas. */
export interface Ailleurs {
  de: string;
  canevas: string;
  /** Une des cartes au bout, à montrer là-bas. */
  vers: string;
  sujets: string[];
}

/** Les traits à montrer : ceux des éléments choisis, ou `tous`. Une carte dans
 * un cadre plié est reliée par son cadre. */
export function filsDuCanevas(rel: Relation[], elements: Elements, canevas: string, choisis: string[], tous: boolean) {
  const fils = new Map<string, Fil>();
  const ailleurs = new Map<string, Ailleurs>();
  const ici = (id: string) => elements[id]?.canvas === canevas;
  for (const r of rel) {
    const bouts = [r.a, r.b].filter(ici).map((id) => montrable(elements, id));
    const choisi = bouts.some((id) => choisis.includes(id));
    if (bouts.length === 2 && bouts[0] !== bouts[1] && (choisi || tous)) {
      const cle = cleDe(bouts[0], bouts[1]);
      ajouter(fils, cle, r.sujets, () => ({ cle, a: bouts[0], b: bouts[1], sujets: [], choisi }));
    }
    const vers = ici(r.a) ? r.b : r.a;
    if (bouts.length === 1 && choisi && elements[vers]) {
      const la = elements[vers].canvas;
      ajouter(ailleurs, `${bouts[0]} ${la}`, r.sujets, () => ({ de: bouts[0], canevas: la, vers, sujets: [] }));
    }
  }
  // Ceux des éléments choisis passent avant, si tout ne tient pas.
  const l = [...fils.values()].sort((x, y) => Number(y.choisi) - Number(x.choisi));
  return { fils: l.slice(0, LIENS_MAX), enTrop: Math.max(0, l.length - LIENS_MAX), ailleurs: [...ailleurs.values()] };
}

/** Les traits que ce message du bus fait vivre : de la carte qui publie à
 * chacune de celles qui le reçoivent. */
export function faireVivre(elements: Elements, evenement: Record<string, unknown>, cartes: string[]): string[] {
  const id = (evenement.de as { id?: unknown } | undefined)?.id;
  if (typeof id !== "string" || !id.startsWith("carte:")) return [];
  const de = montrable(elements, id.slice("carte:".length));
  return cartes.map((c) => montrable(elements, c)).filter((c) => c !== de).map((c) => cleDe(de, c));
}

/** « mesures, réglages », ou « mesures et 3 autres ». */
export const nommer = (sujets: string[]): string =>
  sujets.length <= 2 ? sujets.join(", ") : tr("{valeur} et {valeur2} autres", { valeur: sujets[0], valeur2: sujets.length - 1 });

// ---- Où passe un trait -------------------------------------------------------

export interface Trait {
  de: Point;
  vers: Point;
}

const centre = (b: Boite): Point => ({ x: b.x + b.w / 2, y: b.y + b.h / 2 });

/** Où sort de `b` ce qui va de son centre vers `p`. */
function sortie(b: Boite, p: Point): Point {
  const c = centre(b);
  const [dx, dy] = [p.x - c.x, p.y - c.y];
  const t = Math.min(b.w / 2 / Math.abs(dx), b.h / 2 / Math.abs(dy));
  return { x: c.x + t * dx, y: c.y + t * dy };
}

/** Le trait d'un bord à l'autre ; aucun entre deux éléments qui se touchent. */
export const tracer = (a: Boite, b: Boite): Trait | null =>
  chevauche(a, b, 0) ? null : { de: sortie(a, centre(b)), vers: sortie(b, centre(a)) };

/** Le milieu de ce que la vue montre d'un trait : son nom s'y lit toujours. */
export function milieuVisible({ de, vers }: Trait, vue: Boite): Point | null {
  let [debut, fin] = [0, 1];
  for (const [p, d, bord, taille] of [
    [de.x, vers.x - de.x, vue.x, vue.w],
    [de.y, vers.y - de.y, vue.y, vue.h],
  ]) {
    if (d === 0) {
      if (p < bord || p > bord + taille) return null;
      continue;
    }
    const [t, u] = [(bord - p) / d, (bord + taille - p) / d];
    debut = Math.max(debut, Math.min(t, u));
    fin = Math.min(fin, Math.max(t, u));
  }
  if (debut > fin) return null;
  const m = (debut + fin) / 2;
  return { x: de.x + m * (vers.x - de.x), y: de.y + m * (vers.y - de.y) };
}
