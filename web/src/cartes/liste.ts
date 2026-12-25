// Les éléments d'un canevas en liste, pour le téléphone (docs/telephone.md).

import { apercuDe } from "../apercu";
import { estNavigateur } from "../navigateur";
import type { ElementJSON } from "../schema";

export const TYPES: Record<string, string> = { portal: "Sous-canevas", carte: "Carte", note: "Note" };

export interface CarteListee {
  id: string;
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
      titre: e.text.trim().split("\n")[0].trim() || "Sans titre",
      type: apercuDe(e) ? "Aperçu" : estNavigateur(e) ? "Navigateur" : (TYPES[e.kind] ?? TYPES.note),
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
