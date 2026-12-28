// Où travaille chaque agent (docs/reperes.md § 4) : sur la carte qu'il a écrite
// en dernier, sinon sur ce qui y mène depuis le canevas ouvert.

import { montrable } from "./cadres";
import { type ProjectJSON, canvasPath } from "./schema";

/** Ce qu'un agent a écrit en dernier, et sur quel canevas. */
export interface Lieu {
  element: string;
  canevas: string;
}

/** L'élément du canevas ouvert où se voit ce lieu : la carte, le cadre plié qui
 * la cache, ou le portail du sous-canevas où elle est. */
export function lieuDe(p: Pick<ProjectJSON, "elements" | "canvases">, l: Lieu, canevas: string): string | null {
  const la = p.elements[l.element]?.canvas ?? l.canevas;
  if (la === canevas) return p.elements[l.element] ? montrable(p.elements, l.element) : null;
  const chemin = canvasPath(p as ProjectJSON, la);
  const suite = chemin[chemin.indexOf(canevas) + 1];
  const portail = chemin.includes(canevas) && Object.keys(p.elements).find((id) => p.elements[id].canvas === canevas && p.elements[id].target === suite);
  return portail ? montrable(p.elements, portail) : null;
}
