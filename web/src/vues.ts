// Où l'humain regardait chaque canevas, gardé par ce navigateur : on retrouve
// sa vue en revenant d'un sous-canevas ou en rouvrant le projet.

import type { Camera } from "./gestes";

const cle = (projet: string) => `binome.vues.${projet}`;

function lire(projet: string): Record<string, Camera> {
  try {
    return JSON.parse(localStorage.getItem(cle(projet))!) ?? {};
  } catch {
    // Illisible : comme absent.
    return {};
  }
}

export function vueGardee(projet: string, canevas: string): Camera | null {
  const c = lire(projet)[canevas];
  return c && [c.x, c.y, c.z].every(Number.isFinite) && c.z > 0 ? c : null;
}

export function garderVue(projet: string, canevas: string, c: Camera) {
  try {
    localStorage.setItem(cle(projet), JSON.stringify({ ...lire(projet), [canevas]: c }));
  } catch {
    // Stockage plein ou refusé : la vue repart du début, rien de plus.
  }
}
