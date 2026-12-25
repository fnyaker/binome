// Le flux que la carte Flux doit ouvrir, demandé d'ailleurs (la conversation).
// La carte n'existe pas toujours encore : elle le prend en arrivant.

import { createSignal } from "solid-js";

const [voulu, setVoulu] = createSignal<string | null>(null);

export const vouloirFlux = (id: string) => setVoulu(id);
/** Le flux demandé, une seule fois. */
export function prendreFlux(): string | null {
  const id = voulu();
  if (id) setVoulu(null);
  return id;
}
