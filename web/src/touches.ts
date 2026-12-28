// Les combinaisons de touches (docs/reperes.md § 1) : les lire d'un clavier,
// les écrire d'une seule façon, dire celles qui ne peuvent pas servir. Aucun
// état ici : la page d'une carte s'en sert aussi (cartes/pont-carte.ts).

export interface Pression {
  key: string;
  code: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}

/** Les touches qui ont un nom, tel qu'il est gravé ou dit en français. */
const NOMS: Record<string, string> = {
  " ": "Espace",
  Space: "Espace",
  Delete: "Suppr",
  Backspace: "Retour arrière",
  Enter: "Entrée",
  Escape: "Échap",
  Insert: "Inser",
  Home: "Début",
  End: "Fin",
  PageUp: "Page haut",
  PageDown: "Page bas",
  ArrowUp: "Flèche haut",
  ArrowDown: "Flèche bas",
  ArrowLeft: "Flèche gauche",
  ArrowRight: "Flèche droite",
};
/** Elles n'écrivent rien seules : on attend la suite. */
const EN_ATTENTE = ["Control", "Shift", "Alt", "Meta", "AltGraph", "CapsLock", "Dead", "Unidentified", "Process"];

/** Un signe (« ? », « ! ») : Maj sert à l'écrire, elle ne se dit pas en plus. */
const estSigne = (touche: string) => touche.length === 1 && touche.toLowerCase() === touche.toUpperCase() && !/\d/.test(touche);

const ecrire = (ctrl: boolean, alt: boolean, maj: boolean, touche: string) =>
  [ctrl && "Ctrl", alt && "Alt", maj && !estSigne(touche) && "Maj", touche].filter(Boolean).join("+");

const nommer = (touche: string) => NOMS[touche] ?? (touche.length === 1 ? touche.toUpperCase() : touche);

/** Ce que disent les touches pressées ; deux lectures pour un chiffre, qui se
 * tape avec Maj sur un clavier français et sans sur les autres. */
export function combinaisons(e: Pression): string[] {
  if (EN_ATTENTE.includes(e.key)) return [];
  const lire = (touche: string) => ecrire(e.ctrlKey || e.metaKey, e.altKey, e.shiftKey, touche);
  const chiffre = /^Digit(\d)$/.exec(e.code)?.[1];
  return [...new Set([...(chiffre ? [lire(chiffre)] : []), lire(nommer(e.key))])];
}

export const pressee = (e: Pression, attendues: readonly string[]) => combinaisons(e).some((c) => attendues.includes(c));

/** La touche écrit un caractère dans un champ. */
export const ecritUnSigne = (e: Pression) => e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey;

/** Une combinaison écrite autrement (`Ctrl+Shift+Backspace`), à notre façon. */
export function normale(texte: string): string {
  const parts = texte.trim().split(/\s*\+\s*/);
  // « Ctrl++ » : la touche est le signe lui-même.
  const touche = parts.pop() || (texte.trim() ? "+" : "");
  const avec = (...noms: string[]) => parts.some((p) => noms.includes(p.toLowerCase()));
  return ecrire(avec("ctrl", "meta"), avec("alt"), avec("shift", "maj"), nommer(touche));
}

/** La même pour `aria-keyshortcuts`, dont les noms sont anglais. */
export const ariaDe = (c: string) =>
  c.replace("Ctrl+", "Control+").replace("Maj+", "Shift+").replace(/[^+]+$/, (t) => Object.keys(NOMS).find((k) => k.trim() && NOMS[k] === t) ?? t);

const NAVIGATEUR = ["Ctrl+T", "Ctrl+N", "Ctrl+W", "Ctrl+Maj+T", "Ctrl+Maj+N", "Ctrl+Maj+W"];
const COPIER = ["Ctrl+C", "Ctrl+X", "Ctrl+V"];
const CIRCULER = /(^|\+)(Entrée|Tab|Échap|Flèche .*)$/;
/** Seules, elles n'écrivent rien ; « ? » est là d'origine. */
const SEULES = /^(\?|Suppr|Retour arrière|Inser|Début|Fin|Page .*|F\d+)$/;

/** Pourquoi une combinaison ne peut pas être un raccourci ; `null` : elle peut. */
export function refusDe(c: string): string | null {
  if (COPIER.includes(c) || CIRCULER.test(c)) return `« ${c} » sert déjà à circuler, à valider ou à copier.`;
  if (NAVIGATEUR.includes(c)) return `« ${c} » est gardé par le navigateur : Binome ne le verrait pas.`;
  if (/^(Ctrl|Alt|Maj)\+/.test(c) || SEULES.test(c)) return null;
  return `« ${c} » seule sert à écrire et aux outils des cartes : ajoute Ctrl, Alt ou Maj.`;
}
