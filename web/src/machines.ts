// Les PC reliés à ce Binome (docs/connecteur.md) : ce que montre la rubrique
// « Machines » des réglages.

import { vuIlYA } from "./acces";
import type { Machine } from "./api";

/** Ce qu'offre une machine, s'il est connu, et quand elle était là si elle n'y
 * est plus. */
export function details(m: Machine, maintenant = Date.now()): string {
  const { coeurs, memoireMo } = m.moyens;
  const memoire = memoireMo < 1024 ? `${memoireMo} Mo` : `${Math.floor(memoireMo / 1024)} Go`;
  return [
    coeurs > 0 && `${coeurs} cœur${coeurs > 1 ? "s" : ""}`,
    memoireMo > 0 && `${memoire} de mémoire`,
    !m.reliee && vuIlYA(m.vueLe, maintenant),
  ]
    .filter(Boolean)
    .join(", ");
}

/** Le PC qu'on vient d'ajouter, une fois relié. */
export const arrivee = (avant: Machine[], apres: Machine[]): Machine | null =>
  apres.find((m) => m.reliee && !avant.some((a) => a.id === m.id)) ?? null;
