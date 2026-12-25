// Les sauvegardes des projets, côté interface (docs/sauvegardes.md) : textes
// et saisies de la rubrique « Sauvegardes ». Le moteur vérifie tout.

import type { ProjetSauvegarde, Sauvegarde, Settings } from "./api";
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

/** Après une restauration, la copie de l'état d'avant : la nouvelle sauvegarde
 * « avant une restauration » du projet, qu'il n'avait pas quand on l'a restauré. */
export function retour(
  maintenant: ProjetSauvegarde | undefined,
  avant: ProjetSauvegarde | null,
): Sauvegarde | undefined {
  if (avant === null) return undefined;
  const connues = avant.sauvegardes.map((s) => s.nom);
  return maintenant?.sauvegardes.find((s) => s.raison === "avant-restauration" && !connues.includes(s.nom));
}

/** Les noms exclus, séparés par des virgules. */
export function avecExclus(s: Settings, saisie: string): Settings {
  return { ...s, backupExclude: saisie.split(",").map((n) => n.trim()).filter(Boolean) };
}

/** Le dossier des sauvegardes ; vide : celui par défaut. */
export function avecDossier(s: Settings, saisie: string): Settings {
  return { ...s, backupDir: saisie.trim() || null };
}
