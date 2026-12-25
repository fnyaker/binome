// À qui vont les touches : au champ en cours de saisie, à la fenêtre ou au
// volet ouverts, sinon au projet (Ctrl+Z, Suppr, flèches, coller).

const CHAMPS = 'input, textarea, select, [contenteditable="true"]';

/** Un champ (texte, liste, éditeur de code) a le focus. */
export const champActif = () => !!document.activeElement?.matches(CHAMPS);

/** Rien ne retient les touches : ni champ, ni fenêtre, ni volet. */
export const clavierLibre = () => !champActif() && !document.querySelector('[role="dialog"], [role="menu"], .menu-volet');
