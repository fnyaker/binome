// Internet manque au PC de Binome (docs/entretien.md § 4) : c'est le moteur qui
// le sait, pas ce navigateur, qui est peut-être sur un téléphone.

import { createSignal, onCleanup } from "solid-js";

import type { Connexion } from "./api";

/** Entre deux lectures, en ms. */
export const RYTHME_INTERNET = 30_000;

const [connexion, setConnexion] = createSignal<Connexion | null>(null);

/** Ce qui marche et ce qui attend ; `null` : Internet est là, ou on n'en sait rien. */
export const sansInternet = (): Connexion | null => (connexion()?.internet === false ? connexion() : null);

export async function relireInternet(lire: () => Promise<Connexion>): Promise<void> {
  try {
    setConnexion(await lire());
  } catch {
    // Le moteur se tait : l'interface le dit déjà, et on ne sait plus rien.
    setConnexion(null);
  }
}

/** Relit tant que la page est là, et quand on y revient. */
export function suivreInternet(lire: () => Promise<Connexion>) {
  const relire = () => void relireInternet(lire);
  relire();
  const minuterie = setInterval(relire, RYTHME_INTERNET);
  const QUAND = ["online", "offline", "focus"] as const;
  for (const q of QUAND) window.addEventListener(q, relire);
  onCleanup(() => {
    clearInterval(minuterie);
    for (const q of QUAND) window.removeEventListener(q, relire);
  });
}
