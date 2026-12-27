// Les éléments d'un canevas en liste, pour le téléphone (docs/telephone.md).

import { apercuDe } from "../apercu";
import { estCode } from "../code";
import { estConnaissances } from "../connaissances";
import { estEquipe } from "../equipe";
import { estTournoi } from "../tournoi";
import type { NomIcone } from "../components/Icone";
import { estFichier } from "../fichier";
import { estCarteFlux } from "../flux/modele";
import { estNavigateur } from "../navigateur";
import { iconeModele } from "../modeles";
import { estQualite } from "../qualite";
import type { ElementJSON } from "../schema";

export const TYPES: Record<string, string> = { portal: "Sous-canevas", carte: "Carte", note: "Note" };

/** L'icône d'un élément, la même dans le canevas et dans la liste du téléphone. */
export function iconeDe(e: Pick<ElementJSON, "kind" | "manifeste" | "modele">): NomIcone {
  if (e.kind === "portal") return "sousCanevas";
  if (e.kind !== "carte") return "note";
  if (apercuDe(e)) return "ecran";
  if (estCode(e)) return "code";
  if (estFichier(e)) return "document";
  if (estConnaissances(e)) return "livre";
  if (estEquipe(e)) return "equipe";
  if (estTournoi(e)) return "tournoi";
  if (estCarteFlux(e)) return "flux";
  if (estQualite(e)) return "coche";
  if (estNavigateur(e)) return "reseau";
  return e.modele ? iconeModele({ ...e.modele, canevas: false }) : "carte";
}

function typeDe(e: ElementJSON): string {
  if (apercuDe(e)) return "Aperçu";
  if (estCode(e)) return "Code";
  if (estFichier(e)) return "Fichier";
  if (estConnaissances(e)) return "Connaissances";
  if (estEquipe(e)) return "Équipe";
  if (estTournoi(e)) return "Tournoi";
  if (estCarteFlux(e)) return "Flux";
  if (estQualite(e)) return "Qualité";
  return estNavigateur(e) ? "Navigateur" : (TYPES[e.kind] ?? TYPES.note);
}

export interface CarteListee {
  id: string;
  icone: NomIcone;
  titre: string;
  type: string;
  /** Le sous-canevas où elle mène. */
  canevas?: string;
}

/** Dans l'ordre de lecture : de haut en bas, puis de gauche à droite. */
export function listeCartes(elements: Record<string, ElementJSON>, canevas: string): CarteListee[] {
  return Object.entries(elements)
    .filter(([, e]) => e.canvas === canevas)
    .sort(([a, e], [b, f]) => e.y - f.y || e.x - f.x || a.localeCompare(b))
    .map(([id, e]) => ({
      id,
      icone: iconeDe(e),
      titre: e.text.trim().split("\n")[0].trim() || "Sans titre",
      type: typeDe(e),
      canevas: e.target,
    }));
}

/** La place d'une carte parmi celles qui s'ouvrent en plein écran. */
export function voisines(liste: CarteListee[], id: string) {
  const ids = liste.filter((c) => !c.canevas).map((c) => c.id);
  const i = ids.indexOf(id);
  if (i < 0) return null;
  return { precedente: ids[i - 1] ?? null, suivante: ids[i + 1] ?? null, rang: i + 1, total: ids.length };
}
