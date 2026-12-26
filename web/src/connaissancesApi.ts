// Les routes des connaissances du projet (docs/connaissances.md § 7). La mémoire,
// elle, est dans le document du projet, que ce navigateur a déjà (schema.ts).

import { routesCode } from "./codeApi";
import type { EtatConnaissances, Resultat, TypeSource } from "./connaissances";

/** Ce que la carte montre d'une recherche. */
const LIMITE = 30;

export function connaissancesApi(projet: string) {
  const { appeler } = routesCode(projet, "connaissances");
  return {
    chercher: (q: string, types: TypeSource[]) =>
      appeler<{ resultats: Resultat[]; etat: EtatConnaissances }>("GET", "/chercher", {
        q,
        types: types.length > 0 ? types.join(",") : undefined,
        limite: LIMITE,
      }),
    etat: () => appeler<EtatConnaissances>("GET", "/etat"),
    refaire: () => appeler<EtatConnaissances>("POST", "/refaire", {}, {}),
    /** Trois au plus, tirées du projet. */
    questions: () => appeler<string[]>("GET", "/questions"),
  };
}

export type ConnaissancesApi = ReturnType<typeof connaissancesApi>;
