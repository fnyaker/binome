// Un oui ou non que ce navigateur retient (la minicarte ouverte, tous les liens).

import { createSignal } from "solid-js";

export function creerRetenu(nom: string): [() => boolean, (v: boolean) => void] {
  const cle = `binome.${nom}`;
  const [vu, voir] = createSignal(localStorage.getItem(cle) === "oui");
  return [
    vu,
    (v) => {
      voir(v);
      try {
        localStorage.setItem(cle, v ? "oui" : "non");
      } catch {
        // Stockage plein ou refusé : valable jusqu'au rechargement.
      }
    },
  ];
}
