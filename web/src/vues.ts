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

/** Le canevas et le document ouverts dans un projet. */
export interface Lieu {
  canevas: string | null;
  doc: string | null;
}

const cleLieu = (projet: string) => `binome.lieu.${projet}`;
const texte = (v: unknown) => (typeof v === "string" ? v : null);

export function lieuGarde(projet: string): Lieu {
  let lu: Partial<Record<keyof Lieu, unknown>> | null = null;
  try {
    lu = JSON.parse(localStorage.getItem(cleLieu(projet))!);
  } catch {
    // Illisible : comme absent.
  }
  return { canevas: texte(lu?.canevas), doc: texte(lu?.doc) };
}

export function garderLieu(projet: string, lieu: Lieu) {
  try {
    localStorage.setItem(cleLieu(projet), JSON.stringify(lieu));
  } catch {
    // Stockage plein ou refusé : le projet se rouvre à son début, rien de plus.
  }
}
