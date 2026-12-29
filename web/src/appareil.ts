// Réglages de cet appareil (docs/telephone.md) : le téléphone et le PC ont les
// leurs. Ils restent dans le navigateur et ne partent jamais au moteur.

import { tr } from "./langues/langue";

const CLE = "binome.appareil";

export const TAILLES_TEXTE = [
  { valeur: "petite", libelle: tr("Petite"), echelle: 0.9 },
  { valeur: "normale", libelle: tr("Normale"), echelle: 1 },
  { valeur: "grande", libelle: tr("Grande"), echelle: 1.15 },
  { valeur: "tres-grande", libelle: tr("Très grande"), echelle: 1.3 },
] as const;

/** Les vues d'un projet sur téléphone. */
export const VUES = [
  { valeur: "fil", libelle: tr("Fil") },
  { valeur: "cartes", libelle: tr("Cartes") },
  { valeur: "canevas", libelle: tr("Canevas") },
] as const;

/** Ce que fait le défilement sur le canevas (molette.ts) ; pincer zoome toujours. */
export const MOLETTES = [
  { valeur: "auto", libelle: tr("Deviner") },
  { valeur: "touchpad", libelle: tr("Le défilement déplace") },
  { valeur: "souris", libelle: tr("Le défilement zoome") },
] as const;

/** Une absence plus longue vaut un résumé au retour (docs/notifications.md). */
export const ABSENCES = [
  { valeur: "jamais", libelle: tr("Jamais"), minutes: 0 },
  { valeur: "10", libelle: tr("Après 10 minutes"), minutes: 10 },
  { valeur: "30", libelle: tr("Après 30 minutes"), minutes: 30 },
  { valeur: "120", libelle: tr("Après 2 heures"), minutes: 120 },
  { valeur: "480", libelle: tr("Après 8 heures"), minutes: 480 },
] as const;

export type ModeMolette = (typeof MOLETTES)[number]["valeur"];
export type TailleTexte = (typeof TAILLES_TEXTE)[number]["valeur"];
export type Absence = (typeof ABSENCES)[number]["valeur"];
export type Vue = (typeof VUES)[number]["valeur"];

export interface Appareil {
  texte: TailleTexte;
  /** La vue ouverte au départ, sur téléphone. */
  vue: Vue;
  molette: ModeMolette;
  absence: Absence;
}

export const APPAREIL_DEFAUT: Appareil = { texte: "normale", vue: "fil", molette: "auto", absence: "30" };

const choisir = <T>(choix: readonly { valeur: T }[], v: unknown, defaut: T): T =>
  choix.find((c) => c.valeur === v)?.valeur ?? defaut;

/** Les réglages enregistrés ; une partie absente ou abîmée vaut son défaut. */
export function lireAppareil(): Appareil {
  let lu: Partial<Record<keyof Appareil, unknown>> | null = null;
  try {
    // Rien d'enregistré : `JSON.parse(null)` vaut null.
    lu = JSON.parse(localStorage.getItem(CLE)!);
  } catch {
    // Illisible : comme absent.
  }
  return {
    texte: choisir(TAILLES_TEXTE, lu?.texte, APPAREIL_DEFAUT.texte),
    vue: choisir(VUES, lu?.vue, APPAREIL_DEFAUT.vue),
    molette: choisir(MOLETTES, lu?.molette, APPAREIL_DEFAUT.molette),
    absence: choisir(ABSENCES, lu?.absence, APPAREIL_DEFAUT.absence),
  };
}

export function ecrireAppareil(change: Partial<Appareil>): Appareil {
  const a = { ...lireAppareil(), ...change };
  localStorage.setItem(CLE, JSON.stringify(a));
  return a;
}

/** Les tailles de texte du thème suivent cette échelle (theme/jetons.css). */
export function appliquerTexte(texte: TailleTexte) {
  const echelle = TAILLES_TEXTE.find((t) => t.valeur === texte)!.echelle;
  document.documentElement.style.setProperty("--echelle-texte", echelle === 1 ? "" : String(echelle));
}
