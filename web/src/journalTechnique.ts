// Le journal technique du moteur (docs/entretien.md § 3) : le choix de ce qui
// se montre. Le moteur l'a déjà masqué.

import { tr } from "./langues/langue";

export type Filtre = "tout" | "problemes";

export const FILTRES = [
  { valeur: "tout", libelle: tr("Tout") },
  { valeur: "problemes", libelle: tr("Avertissements et erreurs") },
] as const;

export type Niveau = "erreur" | "avertissement" | null;

/** Ce que dit le début d'une ligne : « 2026-12-27T10:00:00Z  WARN … ». */
export function niveau(ligne: string): Niveau {
  const mot = /^\S+\s+(ERROR|WARN)\s/.exec(ligne)?.[1];
  if (mot === "ERROR") return "erreur";
  return mot === "WARN" ? "avertissement" : null;
}

export interface LigneJournal {
  texte: string;
  niveau: Niveau;
}

/** Les lignes à montrer. La suite d'une erreur sur plusieurs lignes la suit. */
export function lignesMontrees(lignes: string[], filtre: Filtre): LigneJournal[] {
  let enCours: Niveau = null;
  const lues = lignes.map((texte) => {
    // Une ligne neuve commence par sa date.
    if (/^\d{4}-\d\d-\d\dT/.test(texte)) enCours = niveau(texte);
    return { texte, niveau: enCours };
  });
  return filtre === "tout" ? lues : lues.filter((l) => l.niveau !== null);
}

/** Le nom du fichier exporté. */
export const nomExport = (quand: Date): string => `binome-journal-${quand.toISOString().slice(0, 10)}.txt`;
