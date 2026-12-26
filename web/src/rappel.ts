// Reprendre un message déjà envoyé : flèche haut dans un champ vide, comme
// dans un terminal. Un texte commencé ne se remplace jamais.

import type { ChatMessage } from "./chat";

/** Les textes de `moi`, du plus récent au plus ancien, sans deux fois de suite le même. */
export function mesMessages(messages: ChatMessage[], moi: string): string[] {
  return messages
    .filter((m) => m.authorId === moi && m.text.trim())
    .map((m) => m.text)
    .reverse()
    // Stryker disable next-line ArithmeticOperator: comparer au suivant plutôt qu'au précédent garde le même texte.
    .filter((t, i, l) => t !== l[i - 1]);
}

/** Ce que devient le champ ; `rang` : le message rappelé qu'il montre. */
export function rappeler(
  liste: string[],
  texte: string,
  rang: number | null,
  touche: "ArrowUp" | "ArrowDown",
): { texte: string; rang: number | null } | null {
  const montre = texte === liste[rang ?? -1] ? rang : null;
  if (montre === null && texte !== "") return null;
  if (touche === "ArrowUp") {
    const n = montre === null ? 0 : montre + 1;
    return n < liste.length ? { texte: liste[n], rang: n } : null;
  }
  if (montre === null) return null;
  return montre === 0 ? { texte: "", rang: null } : { texte: liste[montre - 1], rang: montre - 1 };
}
