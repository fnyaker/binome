// Les dates de l'interface, toujours en français, quel que soit le navigateur.

/** « 5 déc. 2026, 09:04 » ; avec les secondes à la demande. */
export function dateHeure(d: string | Date, secondes = false): string {
  return new Date(d).toLocaleString("fr-FR", {
    day: "numeric",
    month: "short",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    second: secondes ? "2-digit" : undefined,
  });
}
