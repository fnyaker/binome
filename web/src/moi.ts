// Ce que peut faire celui qui regarde cet écran (docs/acces-distant.md, « Ce
// qu'un appareil peut faire »). Le moteur vérifie chaque demande : ceci sert
// seulement à ne montrer que ce qui marchera.

import { createSignal, onCleanup } from "solid-js";

import { type Moi, api } from "./api";

/** Avant la réponse du moteur : un autre appareil ne le joint qu'en HTTPS. */
const ici = location.protocol !== "https:";

const [moi, setMoi] = createSignal<Moi>(
  { surLaMachine: ici, proprietaire: ici, reglages: ici, terminal: ici },
  { equals: (a, b) => JSON.stringify(a) === JSON.stringify(b) },
);
export { moi };

export const relireMoi = (): Promise<unknown> => api.moi().then(setMoi, () => {});

/** Un droit donné ou retiré ailleurs se voit en revenant sur la page. */
export function suivreMoi() {
  void relireMoi();
  window.addEventListener("focus", relireMoi);
  onCleanup(() => window.removeEventListener("focus", relireMoi));
}
