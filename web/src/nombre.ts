// La saisie d'un nombre dans les réglages.

/** Ce que vaut une saisie : ramenée entre les bornes, arrondie au pas ;
 * `null` : illisible, le champ reprend sa valeur. */
export function lireBorne(texte: string, min: number, max: number, pas = 1): number | null {
  const n = Number(texte.replace(",", "."));
  if (texte.trim() === "" || !Number.isFinite(n)) return null;
  // Compté en pas entiers : 0,1 + 0,2 ne fait pas 0,3.
  const parUnite = Math.round(1 / pas);
  return Math.round(Math.min(max, Math.max(min, n)) * parUnite) / parUnite;
}
