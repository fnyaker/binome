// La couleur de chaque acteur (humains, agents) : une des huit de présence du
// thème. Dans un projet, deux acteurs n'ont la même que s'ils sont plus de huit.

import { createSignal } from "solid-js";

const COULEURS = 8;

/** Celle que donne l'identifiant seul, de 1 à 8. */
function propre(id: string): number {
  let h = 0;
  for (const c of id) h = (h * 31 + c.charCodeAt(0)) % 360;
  return (h % COULEURS) + 1;
}

/** La couleur de chacun, dans l'ordre donné : la sienne, ou la suivante libre. */
export function repartir(ids: string[]): Record<string, number> {
  const out: Record<string, number> = {};
  let prises = new Set<number>();
  for (const id of new Set(ids)) {
    if (prises.size === COULEURS) prises = new Set();
    let n = propre(id);
    while (prises.has(n)) n = (n % COULEURS) + 1;
    prises.add(n);
    out[id] = n;
  }
  return out;
}

const [reparties, setReparties] = createSignal<Record<string, number>>({});

/** Les acteurs du projet ouvert, agents d'abord : ils ont la même couleur sur
 * tous les appareils. */
export const nommerActeurs = (ids: string[]) => setReparties(repartir(ids));

/** Couleur de présence d'un acteur, à n'employer qu'en pastille (jamais en
 * surface ni en texte). */
export const actorColor = (id: string): string => `var(--presence-${reparties()[id] ?? propre(id)})`;
