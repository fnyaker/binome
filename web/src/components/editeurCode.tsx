// CodeMirror 6 aux couleurs du thème, chargé à la première ouverture d'un
// fichier ; chaque langage se charge quand un fichier en a besoin.

import type { LanguageSupport } from "@codemirror/language";
import type { Extension } from "@codemirror/state";

import type { Langue } from "../code";
import { lignes } from "../differences";
import { tr } from "../langues/langue";

/** L'éditeur, sa coloration et son thème. */
export async function chargerEditeur() {
  const [{ EditorView, basicSetup }, vue, etat, langage, { tags }] = await Promise.all([
    import("codemirror"),
    import("@codemirror/view"),
    import("@codemirror/state"),
    import("@codemirror/language"),
    import("@lezer/highlight"),
  ]);
  // La coloration prend les jetons du thème (docs/theme.md).
  const coloration = langage.HighlightStyle.define([
    { tag: [tags.keyword, tags.tagName, tags.heading], color: "var(--accent-ink)" },
    { tag: [tags.heading, tags.strong], fontWeight: "600" },
    { tag: [tags.emphasis], fontStyle: "italic" },
    { tag: [tags.string, tags.attributeValue], color: "var(--success)" },
    { tag: [tags.number, tags.bool, tags.atom], color: "var(--warning)" },
    { tag: [tags.comment], color: "var(--text-dim)", fontStyle: "italic" },
    { tag: [tags.invalid], color: "var(--danger)" },
  ]);
  const theme = EditorView.theme({
    "&": { color: "var(--text)", backgroundColor: "var(--ground)", height: "100%" },
    ".cm-gutters": { backgroundColor: "var(--surface-1)", color: "var(--text-dim)", border: "none" },
    ".cm-content": { fontFamily: "var(--font-mono)", caretColor: "var(--text)" },
    ".cm-activeLine, .cm-activeLineGutter": { backgroundColor: "var(--hover)" },
    "&.cm-focused .cm-selectionBackground, .cm-selectionBackground": { backgroundColor: "var(--accent-wash)" },
  });
  return { EditorView, basicSetup, vue, etat, commun: [langage.syntaxHighlighting(coloration), theme] as Extension };
}

export type Editeur = Awaited<ReturnType<typeof chargerEditeur>>;

/** Le langage d'un fichier, ou rien : il se lit alors sans couleurs. */
export async function chargerLangue(langue: Langue | null): Promise<LanguageSupport | null> {
  switch (langue) {
    case "rust":
      return (await import("@codemirror/lang-rust")).rust();
    case "python":
      return (await import("@codemirror/lang-python")).python();
    case "markdown":
      return (await import("@codemirror/lang-markdown")).markdown();
    case "json":
      return (await import("@codemirror/lang-json")).json();
    case "css":
      return (await import("@codemirror/lang-css")).css();
    case "html":
      return (await import("@codemirror/lang-html")).html();
    case null:
      return null;
    default:
      return (await import("@codemirror/lang-javascript")).javascript({
        typescript: langue.startsWith("ts"),
        jsx: langue.endsWith("x"),
      });
  }
}

/** Les mots du panneau de recherche, qui parle anglais d'origine. */
export const PHRASES = {
  Find: tr("Chercher dans le fichier"),
  Replace: tr("Remplacer par"),
  next: tr("Suivant"),
  previous: tr("Précédent"),
  all: tr("Tout choisir"),
  "match case": tr("Casse"),
  "by word": tr("Mot entier"),
  regexp: tr("Expression"),
  replace: tr("Remplacer"),
  "replace all": tr("Tout remplacer"),
  close: tr("Fermer"),
  "current match": tr("résultat courant"),
  "replaced $ matches": tr("$ remplacements"),
  "replaced match on line $": tr("remplacé à la ligne $"),
  "on line": tr("à la ligne"),
  "Go to line": tr("Aller à la ligne"),
  go: tr("Aller"),
  "Folded lines": tr("Lignes repliées"),
  "Unfolded lines": tr("Lignes dépliées"),
  "folded code": tr("code replié"),
  unfold: tr("déplier"),
  "Fold line": tr("Replier"),
  "Unfold line": tr("Déplier"),
  "Selection deleted": tr("Sélection supprimée"),
};

/** Un morceau de ligne et sa classe de couleur. */
export type Jeton = [texte: string, classe: string];

/** Au-delà, une différence se lit sans couleurs plutôt que de faire attendre. */
const TROP_LONG = 200_000;

/** Les lignes d'un texte, colorées comme dans l'éditeur ; `null` : sans couleurs. */
export async function colorer(texte: string, langue: Langue | null): Promise<Jeton[][] | null> {
  if (texte.length > TROP_LONG) return null;
  const [support, { highlightCode, tagHighlighter, tags }] = await Promise.all([
    chargerLangue(langue),
    import("@lezer/highlight"),
  ]);
  if (!support) return null;
  const classes = tagHighlighter([
    { tag: [tags.keyword, tags.tagName, tags.heading], class: "mot-cle" },
    { tag: [tags.string, tags.attributeValue], class: "chaine" },
    { tag: [tags.number, tags.bool, tags.atom], class: "nombre" },
    { tag: [tags.comment], class: "note" },
  ]);
  const out: Jeton[][] = [[]];
  highlightCode(
    texte,
    support.language.parser.parse(texte),
    classes,
    (t, c) => out.at(-1)!.push([t, c]),
    () => out.push([]),
  );
  // Une coupure de ligne lue autrement décalerait tout : sans couleurs, alors.
  return out.length === lignes(texte).length ? out : null;
}
