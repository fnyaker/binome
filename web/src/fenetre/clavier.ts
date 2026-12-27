// Le clavier d'un téléphone vers une application à fenêtre (docs/apercu.md § 4) :
// il n'envoie pas de touches, il change un texte. On en déduit les touches.

/** Codes X11 (« keysyms ») des touches qui ne sont pas des caractères. */
export const RETOUR = 0xff08;
export const ENTREE = 0xff0d;

function touche(c: string): number {
  if (c === "\n") return ENTREE;
  const code = c.codePointAt(0)!;
  return code <= 0xff ? code : 0x01000000 + code;
}

/** Les touches qui font passer le texte d'`avant` à `apres`. */
export function frappes(avant: string, apres: string): number[] {
  const [a, b] = [[...avant], [...apres]];
  const fin = b.findIndex((c, i) => c !== a[i]);
  const commun = fin < 0 ? b.length : fin;
  return [...a.slice(commun).map(() => RETOUR), ...b.slice(commun).map(touche)];
}
