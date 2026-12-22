// Les sauvegardes des projets, côté interface (docs/sauvegardes.md) : textes
// et saisies de la rubrique « Sauvegardes ». Le moteur vérifie tout.

import type { Sauvegarde, Settings } from "./api";
import { formatSize } from "./voix";

const RAISONS: Record<Sauvegarde["raison"], string> = {
  automatique: "automatique",
  manuelle: "à la demande",
  conversion: "avant un changement de format",
  "avant-restauration": "avant une restauration",
};

export const raisonEnMots = (raison: Sauvegarde["raison"]) => RAISONS[raison];

const ajout = (octets: number) => {
  if (octets === 0) return "rien de nouveau";
  return octets < 100_000 ? "moins de 0,1 Mo ajouté" : `${formatSize(octets)} ajoutés`;
};

/** Une sauvegarde en une ligne : pourquoi, combien, et ce qui manque. */
export function decrire(s: Sauvegarde): string {
  const parties = [
    raisonEnMots(s.raison),
    `${s.fichiers} fichier${s.fichiers > 1 ? "s" : ""}`,
    ajout(s.octets),
  ];
  if (!s.avecFichiers) parties.push("sans les fichiers du projet");
  if (s.illisibles?.length) parties.push(`illisibles : ${s.illisibles.join(", ")}`);
  return parties.join(", ");
}

const borne = (v: number, min: number, max: number) => Math.min(max, Math.max(min, Math.floor(v)));

/** L'intervalle des sauvegardes automatiques, en heures (0 : jamais). */
export function avecIntervalle(s: Settings, heures: number): Settings {
  return Number.isFinite(heures) ? { ...s, backupEvery: borne(heures, 0, 8760) } : s;
}

const BORNES = { backupDays: [1, 3650], backupWeeks: [0, 520] } as const;

/** Combien de jours, puis de semaines, sont gardés. */
export function avecGarde(s: Settings, cle: keyof typeof BORNES, n: number): Settings {
  const [min, max] = BORNES[cle];
  return Number.isFinite(n) ? { ...s, [cle]: borne(n, min, max) } : s;
}

/** Les noms exclus, séparés par des virgules. */
export function avecExclus(s: Settings, saisie: string): Settings {
  return { ...s, backupExclude: saisie.split(",").map((n) => n.trim()).filter(Boolean) };
}

/** Le dossier des sauvegardes ; vide : celui par défaut. */
export function avecDossier(s: Settings, saisie: string): Settings {
  return { ...s, backupDir: saisie.trim() || null };
}
