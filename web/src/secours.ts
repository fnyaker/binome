// Les modèles de secours : une liste ordonnée, le premier qui marche prend le
// relais (voir docs/pannes.md).

import type { Secours } from "./api";

/** Au plus autant. Miroir de `binome_store::secours::MAX_SECOURS`. */
export const MAX_SECOURS = 8;

/** Échange un modèle avec son voisin. */
export function deplacer(liste: Secours[], i: number, pas: -1 | 1): Secours[] {
  const j = i + pas;
  if (!liste[j]) return liste;
  return liste.map((s, k) => (k === i ? liste[j] : k === j ? liste[i] : s));
}

export const retirer = (liste: Secours[], i: number): Secours[] => liste.filter((_, k) => k !== i);

export const enPlace = (liste: Secours[], i: number, change: Partial<Secours>): Secours[] =>
  liste.map((s, k) => (k === i ? { ...s, ...change } : s));

/** Le modèle et l'effort d'un harness ne valent rien pour un autre. */
export const changerHarness = (liste: Secours[], i: number, harness: string): Secours[] =>
  enPlace(liste, i, { harness, model: null, effort: null });

export const ajouter = (liste: Secours[], s: Secours): Secours[] => [...liste, s];

/** Le prochain à ajouter : un harness avec son modèle par défaut, sinon un de
 * ses modèles ; `null` : la liste est pleine, ou tout y est. */
export function proposer(liste: Secours[], harness: { id: string; modeles: string[] }[]): Secours | null {
  if (liste.length >= MAX_SECOURS) return null;
  const possibles = [
    ...harness.map((h) => ({ harness: h.id, model: null })),
    ...harness.flatMap((h) => h.modeles.map((model) => ({ harness: h.id, model }))),
  ];
  const libre = possibles.find(
    (p) => !liste.some((s) => s.harness === p.harness && (s.model ?? null) === p.model && !s.effort),
  );
  return libre ? { ...libre, effort: null } : null;
}
