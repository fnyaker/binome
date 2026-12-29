// Les annotations d'un fichier (docs/fichier.md § 3) : posées par l'humain dans
// l'état de sa carte Fichier, sous `annotation:<id>`, lues par les agents.

import type { ContextItem } from "./chat";
import { citation, compteLignes } from "./code";
import { lignes as enLignes } from "./differences";
import { type Endroit, instantLu, lireInstant } from "./fichier";
import type { Plage } from "./liaisonCode";
import { tr } from "./langues/langue";

/** x, y, largeur, hauteur, de 0 à 1. */
export type Zone = [number, number, number, number];
export interface Lieu {
  page?: number;
  zone?: Zone;
  lignes?: [number, number];
  instant?: number;
}
export interface Annotation {
  chemin: string;
  auteur: string;
  quand: string;
  texte: string;
  ou: Lieu;
  extrait: string;
  etat: "ouverte" | "resolue";
  reponses: { auteur: string; quand: string; texte: string }[];
}
export type AnnotationLue = Annotation & { id: string };

const PREFIXE = "annotation:";
export const cleAnnotation = (id: string) => PREFIXE + id;

const EXTRAIT_MAX = 2000;
/** L'extrait à garder d'un passage. */
export function couper(texte: string): string {
  const t = texte.trim();
  return t.length > EXTRAIT_MAX ? `${t.slice(0, EXTRAIT_MAX - 1)}…` : t;
}

function comprendre(id: string, v: unknown): AnnotationLue | null {
  const a = v as Partial<Annotation> | null;
  if (typeof a?.chemin !== "string" || typeof a.texte !== "string" || typeof a.quand !== "string") return null;
  return { ...(a as Annotation), id, ou: a.ou ?? {}, extrait: a.extrait ?? "", reponses: a.reponses ?? [] };
}

const place = ({ ou }: Annotation) => [ou.page ?? 0, ou.zone?.[1] ?? 0, ou.lignes?.[0] ?? 0, ou.instant ?? 0];

/** Celles de ce fichier, dans son ordre ; les résolues à la fin. */
export function annotationsDe(etat: Record<string, unknown> | undefined, chemin: string): AnnotationLue[] {
  const l = Object.entries(etat ?? {}).flatMap(([cle, v]) => {
    const a = cle.startsWith(PREFIXE) && comprendre(cle.slice(PREFIXE.length), v);
    return a && a.chemin === chemin ? [a] : [];
  });
  const resolue = (a: Annotation) => Number(a.etat === "resolue");
  return l.sort((a, b) => {
    const [pa, pb] = [place(a), place(b)];
    const ecart = resolue(a) - resolue(b) || pa.map((x, i) => x - pb[i]).find((d) => d !== 0);
    return ecart || a.quand.localeCompare(b.quand);
  });
}

// ---- Dire et retrouver un endroit -------------------------------------------

/** « p.3 », « Lignes 2 à 5 », « 1:24 ». */
export function lieuDe(ou: Lieu): string {
  if (ou.page) return `p.${ou.page}`;
  if (ou.lignes) return compteLignes(...ou.lignes);
  if (ou.instant !== undefined) return instantLu(ou.instant);
  return ou.zone ? tr("Zone") : tr("Tout||le fichier");
}

/** Le titre de la pastille : « rapport.pdf p.3 », « film.mp4 1:24 ». */
export function etiquette(chemin: string, ou: Lieu): string {
  if (ou.lignes) return citation(chemin, ...ou.lignes);
  if (ou.page || ou.instant !== undefined) return `${chemin} ${lieuDe(ou)}`;
  return ou.zone ? `${chemin} (zone)` : chemin;
}

/** Où mène une pastille ; un passage de lignes se lit avec `lireCitation`. */
export function lireEtiquette(titre: string): { chemin: string; endroit: Endroit } | null {
  const m = /^(.+) (?:p\.([1-9]\d*)|((?:\d+:)?\d+:\d\d)|\(zone\))$/.exec(titre);
  if (!m) return null;
  const instant = m[3] ? lireInstant(m[3]) : null;
  return { chemin: m[1], endroit: { ...(m[2] && { page: Number(m[2]) }), ...(instant !== null && { instant }) } };
}

/** Le même endroit, pour y aller. */
export const versEndroit = ({ page, lignes, instant }: Lieu): Endroit => ({
  ...(page && { page }),
  ...(lignes && { lignes: { de: lignes[0], a: lignes[1] } }),
  ...(instant !== undefined && { instant }),
});

/** Le fichier n'a plus cet endroit. */
export function estAncienne(ou: Lieu, a: { pages?: number; lignes?: number; duree?: number }): boolean {
  return (ou.page ?? 0) > (a.pages ?? Infinity) || (ou.lignes?.[0] ?? 0) > (a.lignes ?? Infinity) || (ou.instant ?? 0) > (a.duree ?? Infinity);
}

/** Ce qu'un agent reçoit d'une annotation, avec son id pour y répondre. */
export const versAgent = (id: string, a: Annotation): ContextItem => ({
  id: cleAnnotation(id),
  kind: "code",
  title: etiquette(a.chemin, a.ou),
  text: `${a.extrait ? `${a.extrait}\n` : ""}${tr("(Annotation {id} : repondre_annotation y répond ou la résout.)", { id })}`,
});

// ---- Une zone ---------------------------------------------------------------

interface Point {
  x: number;
  y: number;
}
/** Plus petite, c'est un appui. */
const ZONE_MIN = 0.01;
const borne = (v: number) => Math.min(1, Math.max(0, v));
const net = (v: number) => Math.round(v * 10_000) / 10_000;

/** La zone tirée d'un point à l'autre. */
export function zoneDe(a: Point, b: Point): Zone | null {
  const [x1, x2] = [borne(Math.min(a.x, b.x)), borne(Math.max(a.x, b.x))];
  const [y1, y2] = [borne(Math.min(a.y, b.y)), borne(Math.max(a.y, b.y))];
  const [w, h] = [net(x2 - x1), net(y2 - y1)];
  return w < ZONE_MIN || h < ZONE_MIN ? null : [net(x1), net(y1), w, h];
}

/** Ce qu'il faut prendre d'une image de `w` sur `h`, et la taille du résultat. */
export function coupe(zone: Zone | undefined, w: number, h: number, max: number) {
  const [x, y, l, a] = zone ?? [0, 0, 1, 1];
  const r = { x: x * w, y: y * h, w: l * w, h: a * h };
  const k = Math.min(1, max / Math.max(r.w, r.h));
  return { ...r, L: Math.max(1, Math.round(r.w * k)), H: Math.max(1, Math.round(r.h * k)) };
}

/** Un morceau de texte d'une page, à sa place (de 0 à 1). */
export interface Morceau {
  x: number;
  y: number;
  w: number;
  h: number;
  texte: string;
}

/** Ce que la zone prend d'un morceau : les mots qu'elle touche. */
function dedans(m: Morceau, de: number, a: number): string {
  const pas = m.w / m.texte.length;
  return [...m.texte.matchAll(/\S+/g)]
    .filter((mot) => m.x + (mot.index + mot[0].length) * pas > de && m.x + mot.index * pas < a)
    .map((mot) => mot[0])
    .join(" ");
}

/** Le texte d'une zone, ligne par ligne ; sans zone, celui de la page. */
export function texteDansZone(morceaux: Morceau[], zone: Zone = [0, 0, 1, 1]): string {
  const [x, y, w, h] = zone;
  const pris = morceaux.flatMap((m) => {
    const milieu = m.y + m.h / 2;
    const texte = milieu >= y && milieu <= y + h ? dedans(m, x, x + w) : "";
    return texte ? [{ ...m, texte, milieu }] : [];
  });
  pris.sort((a, b) => a.milieu - b.milieu);
  const rangs: (typeof pris)[] = [];
  for (const m of pris) {
    const rang = rangs.at(-1);
    if (rang && m.milieu - rang[0].milieu < rang[0].h / 2) rang.push(m);
    else rangs.push([m]);
  }
  return rangs.map((r) => r.sort((a, b) => a.x - b.x).map((m) => m.texte).join(" ")).join("\n");
}

// ---- Un document Markdown ----------------------------------------------------

/** Les lignes des blocs choisis dans un document rendu ; `debuts` : la première
 * ligne de chaque bloc, `un` et `autre` : celles des deux bouts du choix. */
export function lignesDuDocument(debuts: number[], un: number, autre: number, texte: string): Plage {
  const [de, dernier] = [Math.min(un, autre), Math.max(un, autre)];
  const toutes = enLignes(texte);
  let a = (debuts.find((d) => d > dernier) ?? toutes.length + 1) - 1;
  // Les lignes vides qui suivent n'en sont pas.
  while (a > dernier && !toutes[a - 1]?.trim()) a--;
  return { de, a };
}
