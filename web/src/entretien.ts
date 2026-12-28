// L'entretien de Binome (docs/entretien.md), côté interface : les phrases de la
// place sur le disque et des mises à jour.

import type { LignePlace, MisesAJour, Place, VersionsHarness } from "./api";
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

// ---- Les mises à jour ------------------------------------------------------------

export interface EtatVersion {
  /** La classe de sa pastille. */
  classe: "ready" | "connecting" | "";
  nom: string;
}

const A_JOUR: EtatVersion = { classe: "ready", nom: "À jour" };
const PLUS_RECENT: EtatVersion = { classe: "connecting", nom: "Plus récent" };

export function etatBinome(b: MisesAJour["binome"]): EtatVersion & { detail: string } {
  const ici = `Version ${b.version}${b.commit && `, ${b.commit}`}.`;
  if (b.etat === "nouvelle") return { ...PLUS_RECENT, detail: `${ici} ${b.texte}` };
  if (b.etat === "inconnu") return { classe: "", nom: "Inconnu", detail: `${ici} ${b.pourquoi}` };
  return { ...A_JOUR, detail: ici };
}

export function etatHarness(h: VersionsHarness): EtatVersion {
  if (h.paquets.length === 0) return { classe: "", nom: "Non vérifié" };
  if (h.paquets.some((p) => p.nouvelle)) return PLUS_RECENT;
  return h.paquets.some((p) => p.derniere === null) ? { classe: "", nom: "Inconnu" } : A_JOUR;
}

/** Les versions à prendre pour passer aux dernières publiées. */
export const versDerniere = (h: VersionsHarness): Record<string, string> =>
  Object.fromEntries(h.paquets.flatMap((p) => (p.nouvelle && p.derniere !== null ? [[p.nom, p.derniere]] : [])));

/** Celles qui reviennent à l'origine ; vide : rien n'a changé. */
export const versOrigine = (h: VersionsHarness): Record<string, string> =>
  Object.fromEntries(h.paquets.filter((p) => p.version !== p.origine).map((p) => [p.nom, p.origine]));
