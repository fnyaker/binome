// De quoi apprendre dans une carte (docs/apprentissage.md) : la révision
// espacée des boîtes de Leitner, et la calibration d'une confiance par le score
// de Brier. Servie aux cartes comme bibliothèque `apprendre` (global
// `Apprendre`) ; les modèles Quiz, Prédictions et Débat s'en servent.

import { traducteur } from "../langues/petit";
import en from "./apprendre.en.json";

const { texte, accord } = traducteur({ en });

/** Un jour du calendrier de l'humain : `2026-01-05`. Deux jours se comparent
 * comme des textes. */
export type Jour = string;

export const jour = (d: Date = new Date()): Jour =>
  [d.getFullYear(), String(d.getMonth() + 1).padStart(2, "0"), String(d.getDate()).padStart(2, "0")].join("-");

/** Minuit de ce jour en temps universel : aucun changement d'heure. */
const minuit = (j: Jour): number => Date.parse(`${j}T00:00:00Z`);
const JOUR_MS = 86_400_000;

export const plusTard = (j: Jour, jours: number): Jour => new Date(minuit(j) + jours * JOUR_MS).toISOString().slice(0, 10);

/** « demain », « dans 3 jours ». */
export function dansCombien(j: Jour, aujourdhui: Jour): string {
  const n = (minuit(j) - minuit(aujourdhui)) / JOUR_MS;
  if (n <= 0) return texte("aujourd'hui");
  return n === 1 ? texte("demain") : accord(n, "dans {n} jour", "dans {n} jours");
}

// ---- La révision espacée -----------------------------------------------------

/** Les jours d'attente de chaque boîte. */
const INTERVALLES = [1, 3, 7, 16, 35];
const MAX_BOITES = 10;
const MAX_JOURS = 3650;

/** Les intervalles écrits dans les réglages ; ceux d'origine s'ils ne vont pas. */
export function lireIntervalles(texte: unknown): number[] {
  const l = String(texte ?? "").trim().split(/[\s,;]+/).map(Number);
  const bons = l.length <= MAX_BOITES && l.every((n) => Number.isInteger(n) && n >= 1 && n <= MAX_JOURS);
  return bons ? l : INTERVALLES;
}

/** Où en est une question. */
export interface Revision {
  /** De 1 à la dernière boîte. */
  boite: number;
  prochaine: Jour;
  essais: number;
  reussis: number;
  /** La dernière réponse était bonne. */
  su: boolean;
}

/** Après une réponse : bonne, la question passe à la boîte suivante ; fausse,
 * elle revient à la première. */
export function reviser(avant: Revision | undefined, su: boolean, aujourdhui: Jour, intervalles: number[]): Revision {
  const boite = su ? Math.min((avant?.boite ?? 1) + 1, intervalles.length) : 1;
  return {
    boite,
    prochaine: plusTard(aujourdhui, intervalles[boite - 1]),
    essais: (avant?.essais ?? 0) + 1,
    reussis: (avant?.reussis ?? 0) + Number(su),
    su,
  };
}

export interface Question {
  id: string;
  revision?: Revision;
}

/** Ce qui est à revoir : le plus en retard d'abord, puis les questions neuves. */
export function trier<T extends Question>(questions: T[], aujourdhui: Jour): T[] {
  const dues = questions.filter((q) => q.revision && q.revision.prochaine <= aujourdhui);
  dues.sort((a, b) => a.revision!.prochaine.localeCompare(b.revision!.prochaine));
  return [...dues, ...questions.filter((q) => !q.revision)];
}

/** Combien attendent, combien s'apprennent, combien sont sues (arrivées dans la
 * dernière boîte), et le jour de la prochaine. */
export function bilan(questions: Question[], aujourdhui: Jour, intervalles: number[]) {
  const plusLoin = questions.flatMap((q) => (q.revision && q.revision.prochaine > aujourdhui ? [q.revision] : []));
  const acquises = plusLoin.filter((r) => r.su && r.boite >= intervalles.length).length;
  const jours = plusLoin.map((r) => r.prochaine).sort();
  return {
    aRevoir: questions.length - plusLoin.length,
    enCours: plusLoin.length - acquises,
    acquises,
    prochaine: jours[0] ?? null,
  };
}

// ---- La calibration ----------------------------------------------------------

/** Une prédiction jugée : la confiance annoncée (0 à 100), et ce qu'il en a
 * été (0 : faux, 0,5 : en partie, 1 : juste). */
export interface Pari {
  sur: number;
  juste: number;
}

const moyenne = (l: number[]): number => l.reduce((a, b) => a + b, 0) / l.length;

/** Le score de Brier sur 100 : 0, tu vois toujours juste ; 25, tu réponds
 * « une chance sur deux » à tout ; 100, sûr de toi et toujours dans l'erreur. */
export const score = (paris: Pari[]): number | null =>
  paris.length === 0 ? null : Math.round(100 * moyenne(paris.map((p) => (p.sur / 100 - p.juste) ** 2)));

const TRANCHE = 20;

/** 100 % va avec 80 à 99. */
export const trancheDe = (sur: number): number => Math.min(Math.floor(sur / TRANCHE), 100 / TRANCHE - 1);

/** Par tranche de confiance : ce qui était annoncé, et ce qui s'est vérifié. */
export function tranches(paris: Pari[]): { de: number; a: number; n: number; annonce: number; juste: number }[] {
  return [0, 1, 2, 3, 4].flatMap((i) => {
    const l = paris.filter((p) => trancheDe(p.sur) === i);
    if (l.length === 0) return [];
    return {
      de: i * TRANCHE,
      a: (i + 1) * TRANCHE,
      n: l.length,
      annonce: Math.round(moyenne(l.map((p) => p.sur))),
      juste: Math.round(100 * moyenne(l.map((p) => p.juste))),
    };
  });
}

/** Le score après chaque pari, sur les `fenetre` derniers. */
export const suivi = (paris: Pari[], fenetre: number): number[] =>
  paris.map((_, i) => score(paris.slice(Math.max(0, i + 1 - fenetre), i + 1))!);

/** En dessous, une moyenne ne dit rien. */
const ASSEZ = 5;
/** L'écart, en points, qui ne se remarque pas. */
const ECART = 10;

/** Ce qu'il faut en retenir, en une phrase. */
export function verdict(paris: Pari[]): string {
  const reste = ASSEZ - paris.length;
  if (reste > 0)
    return accord(
      reste,
      "Encore {n} prédiction jugée, et tu verras si ta confiance est bien placée.",
      "Encore {n} prédictions jugées, et tu verras si ta confiance est bien placée.",
    );
  const annonce = Math.round(moyenne(paris.map((p) => p.sur)));
  const juste = Math.round(100 * moyenne(paris.map((p) => p.juste)));
  const ecart = annonce - juste;
  if (ecart > ECART) return texte("Trop sûr : tu annonces {annonce} % en moyenne, tu as raison {juste} % du temps.", { annonce, juste });
  if (ecart < -ECART) return texte("Trop prudent : tu annonces {annonce} % en moyenne, tu as raison {juste} % du temps.", { annonce, juste });
  return texte("Bien placée : tu annonces {annonce} % en moyenne, tu as raison {juste} % du temps.", { annonce, juste });
}

// ---- Les textes --------------------------------------------------------------

/** Un texte et ses passages de code, entre accents graves. */
export function morceaux(texte: string): { texte: string; code: boolean }[] {
  // La capture du découpage met le code aux rangs impairs.
  return texte
    .split(/`([^`]+)`/)
    .map((t, i) => ({ texte: t, code: i % 2 === 1 }))
    .filter((m) => m.texte !== "");
}

// ---- Le clavier --------------------------------------------------------------

const PRENABLES = "button, input, textarea, summary";

/** Redessine `zone` sans perdre le clavier : il reste dans le même champ, ou
 * sur le même bouton, sinon sur celui qui a pris sa place. */
export function garderFocus(zone: HTMLElement, dessiner: () => void) {
  const actif = document.activeElement as HTMLTextAreaElement;
  if (!zone.contains(actif)) return dessiner();
  const tous = () => [...zone.querySelectorAll<HTMLTextAreaElement>(PRENABLES)];
  const pareils = () => tous().filter((e) => e.textContent === actif.textContent && e.tagName === actif.tagName);
  const { id, selectionStart, selectionEnd } = actif;
  const [place, rang] = [tous().indexOf(actif), pareils().indexOf(actif)];
  dessiner();
  if (zone.contains(actif)) return;
  const voisins = pareils();
  const cible =
    tous().find((e) => id && e.id === id) ?? voisins[Math.min(rang, voisins.length - 1)] ?? tous()[Math.min(place, tous().length - 1)];
  cible?.focus();
  // Un bouton ou un curseur n'ont pas de sélection.
  if (id && cible?.id === id && typeof selectionStart === "number") cible.setSelectionRange(selectionStart, selectionEnd);
}
