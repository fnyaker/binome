// Les copies de travail des agents (docs/copies.md) : les types du moteur, et
// ce que la carte Code en dit.

import type { Changement } from "./code";
import { compter, de } from "./mots";
import { tr } from "./langues/langue";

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

export function bilanMiseAJour(nom: string, m: MiseAJour): string {
  if ([...m.repris, ...m.conflits, ...m.gardes].length === 0) return `La copie ${de(nom)} est déjà à jour.`;
  const repris = m.repris.length > 0 ? ` : ${compter(m.repris.length, "fichier")} repris du projet` : "";
  const conflits = m.conflits.length > 0 ? ` Conflits marqués dans ${m.conflits.join(", ")}.` : "";
  const gardes = m.gardes.length > 0 ? ` Gardé de la copie, sans fusion possible : ${m.gardes.join(", ")}.` : "";
  return `La copie ${de(nom)} est à jour${repris}.${conflits}${gardes}`;
}

/** Le message qui confie les conflits à l'agent ; nul : rien à confier. */
export function suiteMiseAJour(c: Copie, m: MiseAJour): string | null {
  if (!c.vivant || m.conflits.length === 0) return null;
  return tr("@{nom} J'ai mis ta copie à jour avec le projet. Règle les conflits marqués dans : {conflits}.", { nom: c.nom, conflits: m.conflits.join(", ") });
}
