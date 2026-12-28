// Les copies de travail des agents (docs/copies.md) : les types du moteur, et
// ce que la carte Code en dit.

import type { Changement } from "./code";
import { de } from "./mots";
import { tr, trn } from "./langues/langue";

export interface Copie {
  /** L'id de son agent. */
  id: string;
  nom: string;
  quand: string;
  fichiers: Changement[];
  /** Combien de fichiers du projet ont changé depuis. */
  retard: number;
  /** L'état montré : on ne reprend que ce qu'on a vu. */
  sceau: string;
  /** Pourquoi rien ne se montre. */
  probleme?: string;
  /** L'agent est encore dans le projet. */
  vivant: boolean;
  /** Il travaille : sa copie change encore. */
  occupe: boolean;
}

export interface MiseAJour {
  repris: string[];
  /** Marqués dans le fichier de la copie. */
  conflits: string[];
  /** Impossibles à fusionner : la copie garde le sien. */
  gardes: string[];
}

export function etatDe(c: Copie): string {
  if (c.occupe) return tr("Au travail");
  if (!c.vivant) return tr("Agent retiré");
  return c.fichiers.length > 0 ? tr("À relire") : tr("Rien de neuf");
}

/** Les copies dont le travail attend l'humain. */
export const nombreARelire = (l: Copie[]): number => l.filter((c) => !c.occupe && c.fichiers.length > 0).length;

function bilanRepris(nom: string, elide: boolean, n: number): string {
  if (n === 0) return elide ? tr("La copie d'{nom} est à jour.", { nom }) : tr("La copie de {nom} est à jour.", { nom });
  return elide
    ? trn(n, "La copie d'{nom} est à jour : {n} fichier repris du projet.", "La copie d'{nom} est à jour : {n} fichiers repris du projet.", { nom })
    : trn(n, "La copie de {nom} est à jour : {n} fichier repris du projet.", "La copie de {nom} est à jour : {n} fichiers repris du projet.", { nom });
}

export function bilanMiseAJour(nom: string, m: MiseAJour): string {
  // Une clé par façon d'écrire « de » : les autres langues n'élident pas.
  const elide = de(nom).startsWith("d'");
  if ([...m.repris, ...m.conflits, ...m.gardes].length === 0)
    return elide ? tr("La copie d'{nom} est déjà à jour.", { nom }) : tr("La copie de {nom} est déjà à jour.", { nom });
  const phrases = [bilanRepris(nom, elide, m.repris.length)];
  if (m.conflits.length > 0) phrases.push(tr("Conflits marqués dans {fichiers}.", { fichiers: m.conflits.join(", ") }));
  if (m.gardes.length > 0) phrases.push(tr("Gardé de la copie, sans fusion possible : {fichiers}.", { fichiers: m.gardes.join(", ") }));
  return phrases.join(" ");
}

/** Le message qui confie les conflits à l'agent ; nul : rien à confier. */
export function suiteMiseAJour(c: Copie, m: MiseAJour): string | null {
  if (!c.vivant || m.conflits.length === 0) return null;
  return tr("@{nom} J'ai mis ta copie à jour avec le projet. Règle les conflits marqués dans : {conflits}.", { nom: c.nom, conflits: m.conflits.join(", ") });
}
