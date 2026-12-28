// Le centre de notifications et le résumé au retour (docs/notifications.md) :
// le moteur calcule, ici on retient ce que l'humain a déjà vu et quand il est
// parti, sur cet appareil.

import { createSignal } from "solid-js";

import type { Ligne as Depense } from "./equipe";
import { prevenir } from "./notifications";
import { tr } from "./langues/langue";
import { memes } from "./pareil";

/** Où mène une ligne. */
export interface Ou {
  t: "message" | "agent" | "flux" | "carte" | "apercu" | "code" | "reglage";
  id: string;
}

export interface Nouvelle {
  /** La même chose garde la même clé. */
  cle: string;
  texte: string;
  quand?: string;
  ou?: Ou;
}

/** L'identifiant de Binome lui-même, à la place d'un projet : ses mises à jour. */
export const APPLICATION = "binome";

/** Ce qu'un projet ouvert attend de l'humain, et ce qui y a échoué. */
export interface DuProjet {
  id: string;
  nom: string;
  attentes: Nouvelle[];
  echecs: Nouvelle[];
}

export interface Resume {
  projet: string;
  depuis?: string;
  attentes: Nouvelle[];
  echecs: Nouvelle[];
  changements: Nouvelle[];
  stats: {
    reponses: number;
    messages: number;
    versions: number;
    fichiers: number;
    plus: number;
    moins: number;
    flux: number;
    agents: Depense[];
  };
}

const lire = (cle: string): unknown => {
  try {
    return JSON.parse(localStorage.getItem(cle)!);
  } catch {
    // Illisible : comme absent.
    return null;
  }
};

// ---- Ce qui est déjà vu ----------------------------------------------------------

const CLE_VUES = "binome.nouvelles-vues";
/** Les plus anciennes s'oublient : le moteur ne les redit plus. */
export const MAX_VUES = 500;

const lireVues = (): string[] => {
  const l = lire(CLE_VUES);
  return Array.isArray(l) ? l.filter((x) => typeof x === "string") : [];
};

const [vues, setVues] = createSignal(lireVues());

const cleDe = (projet: string, n: Nouvelle) => `${projet}/${n.cle}`;
const toutes = (p: DuProjet) => [...p.attentes, ...p.echecs];

/** Celles que l'humain n'a pas encore vues ici. */
export const nonVues = (projets: DuProjet[], deja: string[] = vues()): string[] =>
  projets.flatMap((p) => toutes(p).map((n) => cleDe(p.id, n))).filter((c) => !deja.includes(c));

export function marquerVues(projets: DuProjet[]) {
  const neuves = nonVues(projets, lireVues());
  const l = [...lireVues(), ...neuves].slice(-MAX_VUES);
  localStorage.setItem(CLE_VUES, JSON.stringify(l));
  setVues(l);
}

/** Un autre onglet les a vues. */
export const relireVues = () => setVues(lireVues());

// ---- Le centre -------------------------------------------------------------------

/** Entre deux lectures, en ms. */
export const RYTHME = 20_000;

export interface Centre {
  projets: DuProjet[];
  /** Le moteur ne répond pas : la liste est peut-être vieille. */
  erreur: boolean;
  /** Déjà lu une fois. */
  lu: boolean;
}

const [centre, setCentre] = createSignal<Centre>({ projets: [], erreur: false, lu: false });
export { centre };

/** Ce qui vient d'arriver dans les autres projets que celui qui est ouvert :
 * lui prévient déjà, tout de suite (ProjectView). */
export function arrivees(avant: Centre, apres: DuProjet[], ouvert: string | null): { projet: DuProjet; nouvelle: Nouvelle }[] {
  // La première lecture n'annonce pas ce qui était là avant qu'on arrive.
  if (!avant.lu) return [];
  const connues = avant.projets.flatMap((p) => toutes(p).map((n) => cleDe(p.id, n)));
  return apres
    .filter((p) => p.id !== ouvert)
    .flatMap((projet) => toutes(projet).map((nouvelle) => ({ projet, nouvelle })))
    .filter(({ projet, nouvelle }) => !connues.includes(cleDe(projet.id, nouvelle)));
}

/** Relit le centre maintenant ; prévient par le système s'il le faut. */
export async function relireCentre(lireLe: () => Promise<DuProjet[]>, ouvert: () => string | null): Promise<void> {
  try {
    const lus = await lireLe();
    const avant = centre();
    const projets = memes(avant.projets, lus);
    setCentre({ projets, erreur: false, lu: true });
    const regardee = document.visibilityState === "visible" && document.hasFocus();
    for (const { projet, nouvelle } of arrivees(avant, projets, ouvert()))
      void prevenir({ etiquette: cleDe(projet.id, nouvelle), texte: nouvelle.texte }, projet.nom, regardee, projet.id === APPLICATION ? "/" : `/?projet=${projet.id}`);
  } catch {
    setCentre((c) => ({ ...c, erreur: true }));
  }
}

// ---- Aller voir ------------------------------------------------------------------

const [cible, setCible] = createSignal<{ projet: string; ou: Ou } | null>(null);
export { cible, setCible };

// ---- L'absence -------------------------------------------------------------------

const cleVisite = (projet: string) => `binome.visite:${projet}`;

export interface Visite {
  /** Le dernier geste ici, en ms. */
  vu: number;
  /** Quand la dernière absence a commencé. */
  absence?: number;
}

export function lireVisite(projet: string): Visite | null {
  const v = lire(cleVisite(projet)) as Partial<Visite> | null;
  if (typeof v?.vu !== "number") return null;
  return { vu: v.vu, absence: typeof v.absence === "number" ? v.absence : undefined };
}

/** L'humain fait un geste dans ce projet. Rend le début de son absence si elle
 * a duré `minutes` au moins ; 0 : ne jamais le dire. */
export function noterGeste(projet: string, maintenant: number, minutes: number): number | null {
  const avant = lireVisite(projet);
  const parti = !!avant && maintenant - avant.vu >= Math.max(minutes, 1) * 60_000;
  const absence = parti ? avant.vu : avant?.absence;
  localStorage.setItem(cleVisite(projet), JSON.stringify({ vu: maintenant, absence }));
  return parti && minutes > 0 ? avant.vu : null;
}

// ---- Les mots --------------------------------------------------------------------

const compte = (n: number, un: string, plusieurs: string) => (n === 0 ? [] : [`${n} ${n === 1 ? un : plusieurs}`]);

/** « 2 nouveautés, 1 attente » ; `null` : il ne s'est rien passé. */
export function enBref(r: Resume): string | null {
  if (r.changements.length + r.echecs.length + r.attentes.length === 0) return null;
  return [
    ...compte(r.changements.length, tr("nouveauté"), tr("nouveautés")),
    ...compte(r.attentes.length, tr("chose t'attend"), tr("choses t'attendent")),
    ...compte(r.echecs.length, tr("échec"), tr("échecs")),
  ].join(", ");
}

export type Periode = "absence" | "jour" | "semaine" | "mois" | "tout";

/** Les périodes offertes ; « depuis mon absence » seulement s'il y en a eu une. */
export const periodes = (visite: Visite | null): { valeur: Periode; libelle: string }[] => [
  ...(visite?.absence ? [{ valeur: "absence" as const, libelle: tr("Depuis ma dernière absence") }] : []),
  { valeur: "jour", libelle: tr("Dernières 24 heures") },
  { valeur: "semaine", libelle: tr("7 derniers jours") },
  { valeur: "mois", libelle: tr("30 derniers jours") },
  { valeur: "tout", libelle: tr("Depuis le début") },
];

const JOUR = 86_400_000;

/** Le début d'une période, en ISO ; absent : depuis le début. */
export function debutDe(p: Periode, visite: Visite | null, maintenant: number): string | undefined {
  if (p === "tout") return undefined;
  if (p === "absence" && visite?.absence) return new Date(visite.absence).toISOString();
  return new Date(maintenant - { absence: 1, jour: 1, semaine: 7, mois: 30 }[p] * JOUR).toISOString();
}
