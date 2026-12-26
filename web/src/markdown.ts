// Petit rendu Markdown sûr : produit un arbre de données, jamais du HTML.
// L'interface le transforme en éléments (aucun `innerHTML`), donc rien à échapper.
// Il lit ce que les agents écrivent pour de vrai, pas toute la norme CommonMark.

import { cheminSaisi } from "./code";

export interface Lignes {
  de: number;
  a: number;
}

export type Inline =
  | { t: "text"; text: string }
  | { t: "b" | "i" | "s"; children: Inline[] }
  | { t: "code"; text: string }
  | { t: "a"; href: string; children: Inline[] }
  /** Un fichier du projet : il s'ouvre dans la carte Code. */
  | { t: "fichier"; chemin: string; lignes?: Lignes; children: Inline[] }
  // Dans un document seulement (documentMd.ts) :
  | { t: "img"; src: string; alt: string }
  | { t: "br" };

/** D'autres mises en forme, essayées d'abord : le noeud et la longueur consommée. */
export type Regles = (s: string, i: number) => [Inline, number] | null;

export interface ElementListe {
  blocs: Block[];
  /** Une case à cocher ; absent : une puce ou un numéro. */
  coche?: boolean;
}

export type Alignement = "left" | "center" | "right" | undefined;

export type Block =
  | { t: "p"; inline: Inline[] }
  | { t: "h"; niveau: number; inline: Inline[] }
  | { t: "hr" }
  | { t: "quote"; blocs: Block[] }
  | { t: "ul"; items: ElementListe[] }
  | { t: "ol"; debut: number; items: ElementListe[] }
  | { t: "table"; alignements: Alignement[]; entete: Inline[][]; lignes: Inline[][][] }
  | { t: "code"; lang: string; text: string };

const CLOTURE = /^ {0,3}(`{3,}|~{3,})([^\s`]*)\s*$/;
const TITRE = /^ {0,3}(#{1,6})\s+(.*?)(?:\s+#+)?\s*$/;
const FILET = /^ {0,3}([-*_])(?:\s*\1){2,}\s*$/;
const CITATION = /^ {0,3}> ?(.*)/;
const PUCE = /^(\s*)(?:[-*+]|(\d{1,9})[.)])\s+(.*)/;
const CASE = /^\[([ xX])\]\s+/;
const SEPARATEUR = /^(:)?-+(:)?$/;

const vide = (l: string) => l.trim() === "";
const retrait = (l: string) => l.length - l.trimStart().length;

/** Les cases d'une ligne de tableau ; `\|` est une barre du texte. */
function cases(ligne: string): string[] {
  return ligne
    .trim()
    .replace(/^\|/, "")
    .replace(/(?<!\\)\|$/, "")
    .split(/(?<!\\)\|/)
    .map((c) => c.trim().replaceAll("\\|", "|"));
}

/** Les alignements du tableau qui commence à la ligne `i`, s'il y en a un. */
function tableau(lines: string[], i: number): Alignement[] | null {
  const dessous = lines[i + 1];
  if (!dessous?.includes("|")) return null;
  const traits = cases(dessous).map((c) => SEPARATEUR.exec(c));
  if (traits.length !== cases(lines[i]).length) return null;
  const alignements: Alignement[] = [];
  for (const m of traits) {
    if (!m) return null;
    alignements.push(m[1] ? (m[2] ? "center" : "left") : m[2] ? "right" : undefined);
  }
  return alignements;
}

export const parseMarkdown = (src: string): Block[] => blocs(src.split(/\r?\n/));

function blocs(lines: string[]): Block[] {
  const out: Block[] = [];
  let i = 0;
  const commence = (n: number) =>
    [CLOTURE, TITRE, FILET, CITATION, PUCE].some((re) => re.test(lines[n])) || tableau(lines, n) !== null;
  while (i < lines.length) {
    const line = lines[i];
    if (vide(line)) {
      i++;
      continue;
    }
    const cloture = CLOTURE.exec(line);
    if (cloture) {
      const [, marque, lang] = cloture;
      const fin = (l: string) => {
        const s = l.trim();
        return s.length >= marque.length && s.replaceAll(marque[0], "") === "";
      };
      const corps: string[] = [];
      for (i++; i < lines.length && !fin(lines[i]); i++) corps.push(lines[i]);
      i++; // la clôture (absente tant que la réponse est en cours)
      out.push({ t: "code", lang, text: corps.join("\n") });
      continue;
    }
    const titre = TITRE.exec(line);
    if (titre) {
      out.push({ t: "h", niveau: titre[1].length, inline: parseInline(titre[2]) });
      i++;
      continue;
    }
    if (FILET.test(line)) {
      out.push({ t: "hr" });
      i++;
      continue;
    }
    if (CITATION.test(line)) {
      const dedans: string[] = [];
      // Après la dernière ligne, `undefined` : pas une citation.
      for (let m; (m = CITATION.exec(lines[i])); i++) dedans.push(m[1]);
      out.push({ t: "quote", blocs: blocs(dedans) });
      continue;
    }
    const alignements = tableau(lines, i);
    if (alignements) {
      const rangee = (l: string) => {
        const c = cases(l);
        return alignements.map((_, n) => parseInline(c[n] ?? ""));
      };
      const entete = rangee(line);
      const lignes: Inline[][][] = [];
      for (i += 2; lines[i]?.includes("|"); i++) lignes.push(rangee(lines[i]));
      out.push({ t: "table", alignements, entete, lignes });
      continue;
    }
    const puce = PUCE.exec(line);
    if (puce) {
      const { items, suite } = liste(lines, i, puce);
      out.push(puce[2] ? { t: "ol", debut: Number(puce[2]), items } : { t: "ul", items });
      i = suite;
      continue;
    }
    const para = [line];
    for (i++; i < lines.length && !vide(lines[i]) && !commence(i); i++) para.push(lines[i]);
    out.push({ t: "p", inline: parseInline(para.join("\n")) });
  }
  return out;
}

/** La liste qui commence à la ligne `i` par `premiere` : ses éléments, et la
 * ligne qui la suit. Un élément contient tout ce qui est plus en retrait. */
function liste(lines: string[], i: number, premiere: RegExpExecArray): { items: ElementListe[]; suite: number } {
  const bord = premiere[1].length;
  const items: ElementListe[] = [];
  /** L'élément de cette même liste écrit à la ligne `n`. */
  const element = (n: number) => {
    const m = FILET.test(lines[n]) ? null : PUCE.exec(lines[n]);
    return m && !m[2] === !premiere[2] ? m : null;
  };
  const dedans = (n: number) => retrait(lines[n]) >= bord + 2;
  for (;;) {
    // Des lignes vides séparent deux éléments, ou deux blocs d'un élément.
    let n = i;
    while (n < lines.length && vide(lines[n])) n++;
    // Après la dernière ligne, `undefined` : ni filet, ni puce.
    const m = element(n);
    if (!m) break;
    const case_ = CASE.exec(m[3]);
    const marge = lines[n].length - m[3].length;
    const corps = [case_ ? m[3].slice(case_[0].length) : m[3]];
    for (i = n + 1; ; i = n + 1) {
      for (n = i; n < lines.length && vide(lines[n]); n++);
      if (n === lines.length || !dedans(n)) break;
      for (; i < n; i++) corps.push("");
      corps.push(lines[n].slice(Math.min(marge, retrait(lines[n]))));
    }
    items.push({ blocs: blocs(corps), ...(case_ && { coche: case_[1] !== " " }) });
  }
  return { items, suite: i };
}

/** La typographie française, à l'affichage seulement : « Code » ne se coupe
 * pas après son guillemet. Même longueur : les places dans le texte restent. */
export const insecables = (s: string): string => s.replace(/(?<=«) | (?=»|[:;!?](?:\s|$))/g, "\u00a0");

const CODE = /`([^`\n]+)`/y;
const GRAS = /\*\*(?=\S)([\s\S]+?)\*\*/y;
const ITALIQUE = /\*(?=[^\s*])([^*]+?)\*/y;
// Un souligné collé à une lettre fait partie d'un nom : mon_nom_long.
const GRAS_SOULIGNE = /(?<![\p{L}\p{N}_])__(?=\S)([^_]+)__(?![\p{L}\p{N}_])/uy;
const ITALIQUE_SOULIGNE = /(?<![\p{L}\p{N}_])_(?=\S)([^_]+)_(?![\p{L}\p{N}_])/uy;
const BARRE = /~~(?=\S)([^~]+)~~/y;
const LIEN = /\[([^\]\n]+)\]\(([^\s)]+)\)/y;
const URL_NUE = /https?:\/\/[^\s<>]*[^\s<>.,;:!?)\]]/y;

/** `src/a.rs:12`, `src/a.rs#L3-L9` : le fichier du projet et ses lignes ;
 * `null` si la cible n'en est pas un. */
export function lienFichier(cible: string): { chemin: string; lignes?: Lignes } | null {
  const m = /^([^\s:#]+)(?:(?::|#L)(\d+)(?:-L?(\d+)|:\d+)?)?$/.exec(cible);
  // Sans dossier ni extension, un mot entre parenthèses n'est pas un fichier.
  if (!m || !/[./]/.test(m[1])) return null;
  const c = cheminSaisi(m[1].replace(/^\/projet\//, ""));
  if ("erreur" in c) return null;
  const de = Number(m[2]);
  return de ? { ...c, lignes: { de, a: Number(m[3] ?? de) } } : c;
}

function at(re: RegExp, s: string, i: number): RegExpExecArray | null {
  re.lastIndex = i;
  return re.exec(s);
}

/** Reconnaît une mise en forme à la position `i` : le noeud et la longueur consommée. */
function inlineAt(s: string, i: number, plus?: Regles): [Inline, number] | null {
  const autre = plus?.(s, i);
  if (autre) return autre;
  let m: RegExpExecArray | null;
  if ((m = at(CODE, s, i))) return [{ t: "code", text: m[1] }, m[0].length];
  if ((m = at(GRAS, s, i) ?? at(GRAS_SOULIGNE, s, i))) return [{ t: "b", children: parseInline(m[1], plus) }, m[0].length];
  if ((m = at(ITALIQUE, s, i) ?? at(ITALIQUE_SOULIGNE, s, i))) return [{ t: "i", children: parseInline(m[1], plus) }, m[0].length];
  if ((m = at(BARRE, s, i))) return [{ t: "s", children: parseInline(m[1], plus) }, m[0].length];
  if ((m = at(LIEN, s, i))) {
    const children = parseInline(m[1], plus);
    if (/^https?:\/\//.test(m[2])) return [{ t: "a", href: m[2], children }, m[0].length];
    const f = lienFichier(m[2]);
    return f && [{ t: "fichier", ...f, children }, m[0].length];
  }
  if ((m = at(URL_NUE, s, i))) return [{ t: "a", href: m[0], children: [{ t: "text", text: m[0] }] }, m[0].length];
  return null;
}

export function parseInline(s: string, plus?: Regles): Inline[] {
  const out: Inline[] = [];
  let buf = "";
  const flush = () => {
    if (buf) out.push({ t: "text", text: buf });
    buf = "";
  };
  let i = 0;
  while (i < s.length) {
    const hit = inlineAt(s, i, plus);
    if (hit?.[0].t === "text") {
      buf += hit[0].text;
      i += hit[1];
    } else if (hit) {
      flush();
      out.push(hit[0]);
      i += hit[1];
    } else {
      buf += s[i++];
    }
  }
  flush();
  return out;
}
