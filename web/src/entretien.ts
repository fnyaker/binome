// L'entretien de Binome (docs/entretien.md), côté interface : les phrases de la
// place sur le disque.

import type { LignePlace, Place } from "./api";
import { dateHeure } from "./dates";
import { formatSize } from "./voix";

/** Sous ce poids, dire « 0,0 Mo » n'apprend rien. */
const PRESQUE_RIEN = 100_000;

export function poids(octets: number): string {
  if (octets === 0) return "rien";
  return octets < PRESQUE_RIEN ? "moins de 0,1 Mo" : formatSize(octets);
}

/** Ce que Binome garde, et ce qui reste sur le disque. */
export function resumePlace(p: Place): string {
  const pris = p.postes.reduce((n, poste) => n + poste.octets, 0);
  const garde = pris === 0 ? "Binome ne garde rien." : `Binome garde ${poids(pris)}.`;
  if (p.libre === null || p.taille === null) return garde;
  return `${garde} Il reste ${formatSize(p.libre)} sur ${formatSize(p.taille)}.`;
}

/** Ce que rend le nettoyage d'une ligne. */
export const rendu = (l: LignePlace): string =>
  l.rendus < PRESQUE_RIEN ? "ne rend presque rien" : `rend ${formatSize(l.rendus)}`;

/** Le détail d'une ligne ; celui d'un projet de la corbeille est une date. */
export function detail(l: LignePlace): string {
  if (!l.detail) return "";
  return l.cle.startsWith("corbeille:") ? `jeté le ${dateHeure(l.detail)}` : l.detail;
}
