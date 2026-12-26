// Rejouer une exécution, et avancer pas à pas (docs/flux.md § 6) : ce que
// l'interface en dit. Le moteur décide.

import type { Flux, Noeud, Sorte } from "./modele";
import { type Etape, type Recit, enCours } from "./recits";

/** Les étapes qui agissent hors du flux. */
const AGISSENT: Sorte[] = ["agent", "script", "sous_flux", "afficher", "publier"];

type Etapes = Record<string, Etape>;

/** Les étapes d'où l'on peut repartir. */
export const departsPossibles = (flux: Flux, etapes: Etapes): Noeud[] => flux.noeuds.filter((n) => n.sorte !== "depart" && !!etapes[n.id]);

/** Les étapes déjà jouées qui agiraient de nouveau, après `depuis`. */
export function effetsJoues(flux: Flux, etapes: Etapes, depuis: string | null): Noeud[] {
  const suite = new Set<string>(depuis === null ? flux.noeuds.map((n) => n.id) : [depuis]);
  // Un ensemble parcouru pendant qu'il grandit : chaque étape n'y entre qu'une fois.
  for (const id of suite) for (const l of flux.liens) if (l.de === id) suite.add(l.vers);
  return flux.noeuds.filter((n) => suite.has(n.id) && n.id !== depuis && AGISSENT.includes(n.sorte) && !!etapes[n.id]);
}

/** Les étapes prêtes, qui attendent qu'on les fasse partir. */
export const prets = (flux: Flux, r: Pick<Recit, "etat" | "etapes">): Noeud[] =>
  enCours(r) ? flux.noeuds.filter((n) => r.etapes[n.id]?.etat === "pause") : [];

/** Les étapes juste avant celle-ci, qui ont donné quelque chose. */
export const avantElles = (flux: Flux, etapes: Etapes, id: string): Noeud[] =>
  flux.noeuds.filter((n) => n.sorte !== "depart" && !!etapes[n.id] && flux.liens.some((l) => l.de === n.id && l.vers === id));
