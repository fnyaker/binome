// À qui vont les touches : au champ en cours de saisie, à la fenêtre ou au
// volet ouverts, sinon au projet (Ctrl+Z, Suppr, flèches, coller).

const CHAMPS = 'input, textarea, select, [contenteditable="true"]';

/** Un champ (texte, liste, éditeur de code) a le focus. */
export const champActif = () => !!document.activeElement?.matches(CHAMPS);

/** Rien ne retient les touches : ni champ, ni fenêtre, ni volet, ni ligne du temps. */
export const clavierLibre = () => !champActif() && !document.querySelector('[role="dialog"], [role="menu"], .menu-volet, .temps');

/** Au-delà, l'humain ne fait plus que regarder ce qu'il a écrit. */
const PAUSE_MS = 15_000;

/** L'humain écrit : `derniere`, le moment de sa dernière touche. On ne lui prend
 * pas l'écran ; un champ vide, lui, vient d'être envoyé. */
export function ecrit(derniere: number, maintenant: number): boolean {
  if (!champActif() || maintenant - derniere >= PAUSE_MS) return false;
  const champ = document.activeElement as HTMLElement & { value?: string };
  return !!(champ.value ?? champ.textContent ?? "").trim();
}
