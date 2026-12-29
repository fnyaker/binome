// Le mode tournoi (docs/tournoi.md) : la même tâche à plusieurs modèles. La
// carte garde le tournoi dans son état ; ici, les types et les mots.

import type { Secours } from "./api";
import type { Copie } from "./copies";
import { type Somme, jetonsDe } from "./equipe";
import { retirer } from "./secours";
import { tr } from "./langues/langue";

/** Miroirs de `tournois.rs`. */
export const MIN_COUREURS = 2;
export const MAX_COUREURS = 6;
/** Le flux livré qui départage. */
export const JUGE_LIVRE = "livre:departager";

export interface Coureur extends Secours {
  /** L'id de son agent. */
  id: string;
  /** Sa copie ; vide : elle porte l'id de son agent. */
  copie?: string;
  nom: string;
  etat: "court" | "fini" | "echec" | "arrete";
  /** Ce qu'il dit de son travail, ou pourquoi il a échoué. */
  dit: string;
  message: string | null;
  dureeMs: number;
  somme: Somme;
}

export interface Tournoi {
  etat: "court" | "juge" | "fini";
  consigne: string;
  coureurs: Coureur[];
  juge: string;
  seul: boolean;
  avis: { coureur: string; raison: string } | null;
  choisi: string | null;
}

/** Ce que l'humain prépare. */
export interface Preparation {
  consigne: string;
  coureurs: Secours[];
  juge: string;
  seul: boolean;
}

type Element = { manifeste?: unknown; etat?: unknown };

export function estTournoi(el: Element): boolean {
  return (el.manifeste as { tournoi?: unknown } | null | undefined)?.tournoi === true;
}

const cle = (el: Element | undefined, nom: string) => (el?.etat as Record<string, unknown> | undefined)?.[nom];

export const tournoiDe = (el: Element | undefined): Tournoi | null => (cle(el, "tournoi") as Tournoi | undefined) ?? null;

/** La préparation gardée par la carte ; sinon celle du dernier tournoi ;
 * sinon `defaut`. */
export function preparationDe(el: Element | undefined, defaut: Secours[]): Preparation {
  const t = tournoiDe(el);
  const lue = (cle(el, "preparation") as Partial<Preparation> | undefined) ?? (t ? reprise(t) : {});
  return { consigne: lue.consigne ?? "", coureurs: lue.coureurs ?? defaut, juge: lue.juge ?? "", seul: lue.seul ?? false };
}

const reprise = (t: Tournoi): Preparation => ({
  consigne: t.consigne,
  coureurs: t.coureurs.map(({ harness, model, effort }) => ({ harness, model: model ?? null, effort: effort ?? null })),
  juge: t.juge,
  seul: t.seul,
});

/** Pourquoi le tournoi ne peut pas partir ; `null` : il peut. */
export function empechement(p: Preparation): string | null {
  if (!p.consigne.trim()) return tr("Écris d'abord la tâche.");
  if (p.coureurs.length < MIN_COUREURS) return tr("Il faut au moins deux modèles.");
  return p.coureurs.length > MAX_COUREURS ? tr("{MAX_COUREURS} modèles au plus.", { MAX_COUREURS }) : null;
}

/** Un tournoi garde au moins deux modèles. */
export const sansCoureur = (l: Secours[], i: number): Secours[] => (l.length > MIN_COUREURS ? retirer(l, i) : l);

export const ETATS: Record<Coureur["etat"], string> = { court: tr("Au travail"), fini: tr("Fini"), echec: tr("En échec"), arrete: tr("Arrêté") };

/** Ce qui distingue chacun parmi ceux qui ont fini : seulement si on peut
 * comparer, et s'il est seul en tête. */
export function distinctions(coureurs: Coureur[]): Map<string, string[]> {
  const out = new Map<string, string[]>();
  const finis = coureurs.filter((c) => c.etat === "fini");
  if (finis.length < 2) return out;
  const premier = (mot: string, valeur: (c: Coureur) => number) => {
    const min = Math.min(...finis.map(valeur));
    const tete = finis.filter((c) => valeur(c) === min);
    if (tete.length === 1) out.set(tete[0].id, [...(out.get(tete[0].id) ?? []), mot]);
  };
  // À la seconde, comme on le montre.
  premier(tr("le plus rapide"), (c) => Math.round(c.dureeMs / 1000));
  if (finis.every((c) => c.somme.tours > 0 && c.somme.sansCout === 0)) premier(tr("le moins cher"), (c) => c.somme.cout);
  else if (finis.every((c) => c.somme.estimes === 0)) premier(tr("le moins de jetons"), (c) => jetonsDe(c.somme));
  return out;
}

/** L'id de la copie d'un coureur. */
export const saCopie = (c: Coureur): string => c.copie || c.id;

/** Les copies des autres, à effacer une fois le choix fait. */
export const aRanger = (t: Tournoi, copies: Copie[]): string[] =>
  copies.filter((c) => t.coureurs.some((x) => x.id !== t.choisi && saCopie(x) === c.id)).map((c) => c.id);
