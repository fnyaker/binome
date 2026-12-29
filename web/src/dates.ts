// Les dates de l'interface, dans la langue de Binome, quel que soit le navigateur.

import { region } from "./langues/langue";

/** « 5 déc. 2026, 09:04 » ; avec les secondes à la demande. */
export function dateHeure(d: string | Date, secondes = false): string {
  return new Date(d).toLocaleString(region(), {
    day: "numeric",
    month: "short",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    second: secondes ? "2-digit" : undefined,
  });
}
