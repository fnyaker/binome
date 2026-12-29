// Les sauvegardes des projets, côté interface (docs/sauvegardes.md) : textes
// et saisies de la rubrique « Sauvegardes ». Le moteur vérifie tout.

import type { ProjetSauvegarde, Sauvegarde, Settings } from "./api";
import { formatSize } from "./voix";
import { tr } from "./langues/langue";

const RAISONS: Record<Sauvegarde["raison"], string> = {
  automatique: tr("automatique"),
  manuelle: tr("à la demande"),
  conversion: tr("avant un changement de format"),
  "avant-restauration": tr("avant une restauration"),
};

export const raisonEnMots = (raison: Sauvegarde["raison"]) => RAISONS[raison];

const ajout = (octets: number) => {
  if (octets === 0) return tr("rien de nouveau");
  return octets < 100_000 ? tr("moins de 0,1 Mo ajouté") : tr("{formatSize} ajoutés", { formatSize: formatSize(octets) });
};

/** Une sauvegarde en une ligne : pourquoi, combien, et ce qui manque. */
export function decrire(s: Sauvegarde): string {
  const parties = [
    raisonEnMots(s.raison),
    `${s.fichiers} fichier${s.fichiers > 1 ? "s" : ""}`,
    ajout(s.octets),
  ];
  if (!s.avecFichiers) parties.push(tr("sans les fichiers du projet"));
  if (s.illisibles?.length) parties.push(tr("illisibles : {illisibles}", { illisibles: s.illisibles.join(", ") }));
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
