// L'onglet du navigateur : son titre, et s'il est regardé.

import { createSignal } from "solid-js";

const visible = () => document.visibilityState === "visible";
const [pageVisible, setPageVisible] = createSignal(visible());
document.addEventListener("visibilitychange", () => setPageVisible(visible()));
export { pageVisible };

/** « (2) Robot · Binome » : ce qui attend l'humain se voit depuis un autre onglet. */
export function titreOnglet(projet: string, aVoir: number): string {
  const nom = projet.trim() ? `${projet.trim()} · Binome` : "Binome";
  return aVoir > 0 ? `(${aVoir}) ${nom}` : nom;
}
