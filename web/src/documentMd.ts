// Un document Markdown entier (docs/fichier.md § 1) : titres, listes emboîtées,
// tables, citations, images. Comme markdown.ts, dont il reprend les mises en
// forme, il produit un arbre de données, jamais du HTML : rien à échapper.

import { type Inline, type Regles, parseInline } from "./markdown";

export type Alignement = "left" | "center" | "right" | null;
type Contenu =
  | { t: "h"; niveau: number; inline: Inline[]; ancre: string }
  | { t: "p"; inline: Inline[] }
  | { t: "code"; lang: string; text: string }
  | { t: "citation"; blocs: Contenu[] }
  /** `debut` : le premier numéro ; `null` : des puces. */
  | { t: "liste"; debut: number | null; elements: { coche: boolean | null; blocs: Contenu[] }[] }
  | { t: "table"; aligne: Alignement[]; entete: Inline[][]; lignes: Inline[][][] }
  | { t: "trait" };
export type BlocSimple = Contenu;
/** Un bloc et la ligne de la source où il commence. */
export type BlocDoc = Contenu & { ligne: number };

// ---- Dans une ligne ---------------------------------------------------------

/** Une cible : entre chevrons, ou sans espace, avec des parenthèses appariées. */
const CIBLE = String.raw`(?:<([^<>\n]*)>|((?:[^\s()]|\([^\s()]*\))+))(?:\s+(?:"[^"]*"|'[^']*'))?\s*\)`;
const IMAGE = new RegExp(String.raw`!\[([^\]\n]*)\]\(\s*${CIBLE}`, "y");
const LIEN = new RegExp(String.raw`\[((?:!\[[^\]\n]*\]\([^)\n]*\)|[^\][\n])+)\]\(\s*${CIBLE}`, "y");
const ADRESSE = /<((?:https?:\/\/|mailto:)[^\s<>]+)>/y;
const CODE = /(`+)(?!`)([^\n]*?[^`\n])\1(?!`)/y;
const GRAS = /__(?=\S)([\s\S]*?\S)__(?![\p{L}\p{N}_])/uy;
const ITALIQUE = /_(?=[^\s_])([\s\S]*?[^\s_])_(?![\p{L}\p{N}_])/uy;
const BARRE = /~~(?=\S)([\s\S]+?)~~/y;
const RETOUR = /(?: {2,}|\\)\n/y;
const PROTEGE = /\\([!-/:-@[-`{-~])/y;
const ENTITE = /&(amp|lt|gt|quot|nbsp);/y;
const ENTITES: Record<string, string> = { amp: "&", lt: "<", gt: ">", quot: '"', nbsp: "\u00a0" };
const LETTRE = /[\p{L}\p{N}]/u;

const regles: Regles = (s, i) => {
  const lire = (re: RegExp) => ((re.lastIndex = i), re.exec(s));
  let m: RegExpExecArray | null;
  if ((m = lire(PROTEGE))) return [{ t: "text", text: m[1] }, 2];
  if ((m = lire(RETOUR))) return [{ t: "br" }, m[0].length];
  if ((m = lire(CODE))) return [{ t: "code", text: m[2].length > 2 ? m[2].replace(/^ (.*) $/, "$1") : m[2] }, m[0].length];
  if ((m = lire(IMAGE))) return [{ t: "img", src: m[2] ?? m[3], alt: m[1] }, m[0].length];
  if ((m = lire(LIEN))) return [{ t: "a", href: m[2] ?? m[3], children: parseInline(m[1], regles) }, m[0].length];
  if ((m = lire(ADRESSE))) return [{ t: "a", href: m[1], children: [{ t: "text", text: m[1] }] }, m[0].length];
  if ((m = lire(ENTITE))) return [{ t: "text", text: ENTITES[m[1]] }, m[0].length];
  if ((m = lire(BARRE))) return [{ t: "s", children: parseInline(m[1], regles) }, m[0].length];
  // Dans un mot (un_nom_long), un souligné n'est qu'un souligné.
  if (s[i] === "_" && !LETTRE.test(s[i - 1] ?? "") && s[i - 1] !== "_") {
    if ((m = lire(GRAS))) return [{ t: "b", children: parseInline(m[1], regles) }, m[0].length];
    if ((m = lire(ITALIQUE))) return [{ t: "i", children: parseInline(m[1], regles) }, m[0].length];
  }
  return null;
};

const enLigne = (s: string) => parseInline(s, regles);

/** Le texte nu, sans mise en forme. */
export const texteDe = (l: Inline[]): string =>
  l.map((n) => ("text" in n ? n.text : "children" in n ? texteDe(n.children) : n.t === "img" ? n.alt : " ")).join("");

// ---- Les blocs --------------------------------------------------------------

const TITRE = /^ {0,3}(#{1,6})(?:[ \t]+(.*?))?(?:[ \t]+#+)?[ \t]*$/;
const SOULIGNE = /^ {0,3}(=+|-+)[ \t]*$/;
const TRAIT = /^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/;
const CLOTURE = /^( {0,3})(`{3,}|~{3,})[ \t]*([^\s`]*)[^`]*$/;
const PUCE = /^( {0,3})([-*+]|\d{1,9}[.)])( +|$)(.*)$/;
const CITE = /^ {0,3}> ?/;
const RETRAIT = /^(?: {4}|\t)/;
const COCHE = /^\[([ xX])\]\s+/;
const SEPARATEUR = /^ {0,3}\|?[ \t]*:?-+:?[ \t]*(?:\|[ \t]*:?-+:?[ \t]*)*\|?[ \t]*$/;

const vide = (l: string | undefined) => l === undefined || l.trim() === "";
/** Cette ligne ouvre un autre bloc, même collée à un paragraphe. */
const coupe = (l: string) => TITRE.test(l) || TRAIT.test(l) || CLOTURE.test(l) || CITE.test(l) || PUCE.test(l);

/** Les cellules d'une ligne de table ; `\|` est une barre du texte. */
const cellules = (l: string): string[] =>
  l
    .trim()
    .replace(/^\|/, "")
    .replace(/(?<!\\)\|$/, "")
    .split(/(?<!\\)\|/)
    .map((c) => c.trim().replaceAll("\\|", "|"));

const alignementDe = (c: string): Alignement => {
  const [gauche, droite] = [c.startsWith(":"), c.endsWith(":")];
  return gauche && droite ? "center" : droite ? "right" : gauche ? "left" : null;
};

function creerLecteur() {
  const ancres = new Map<string, number>();
  const titre = (niveau: number, brut: string): Contenu => {
    const inline = enLigne(brut);
    const nom = texteDe(inline)
      .toLowerCase()
      .replace(/[^\p{L}\p{N}\s_-]/gu, "")
      .trim()
      .replace(/\s/g, "-");
    const n = ancres.get(nom) ?? 0;
    ancres.set(nom, n + 1);
    return { t: "h", niveau, inline, ancre: n > 0 ? `${nom}-${n}` : nom };
  };

  /** Lit des lignes ; `dire` reçoit chaque bloc et la ligne où il commence. */
  const lire = (lignes: string[], dire: (b: Contenu, i: number) => void) => {
    let i = 0;
    while (i < lignes.length) {
      const debut = i;
      const l = lignes[i];
      if (vide(l)) {
        i++;
        continue;
      }
      if (l.trimStart().startsWith("<!--")) {
        while (i < lignes.length && !lignes[i].includes("-->")) i++;
        i++;
        continue;
      }
      const cloture = CLOTURE.exec(l);
      if (cloture) {
        const [, retrait, marque, lang] = cloture;
        const fin = new RegExp(`^ {0,3}\\${marque[0]}{${marque.length},}[ \\t]*$`);
        const corps: string[] = [];
        for (i++; i < lignes.length && !fin.test(lignes[i]); i++) corps.push(lignes[i].replace(new RegExp(`^ {0,${retrait.length}}`), ""));
        i++;
        dire({ t: "code", lang, text: corps.join("\n") }, debut);
        continue;
      }
      if (RETRAIT.test(l)) {
        const corps: string[] = [];
        for (; i < lignes.length && (RETRAIT.test(lignes[i]) || vide(lignes[i])); i++) corps.push(lignes[i].replace(RETRAIT, ""));
        dire({ t: "code", lang: "", text: corps.join("\n").trimEnd() }, debut);
        continue;
      }
      const t = TITRE.exec(l);
      if (t) {
        dire(titre(t[1].length, t[2] ?? ""), debut);
        i++;
        continue;
      }
      if (TRAIT.test(l)) {
        dire({ t: "trait" }, debut);
        i++;
        continue;
      }
      if (CITE.test(l)) {
        const corps: string[] = [];
        for (; i < lignes.length && !vide(lignes[i]) && (CITE.test(lignes[i]) || !coupe(lignes[i])); i++) corps.push(lignes[i].replace(CITE, ""));
        dire({ t: "citation", blocs: dedans(corps) }, debut);
        continue;
      }
      if (PUCE.test(l)) {
        i = liste(lignes, i, (b) => dire(b, debut));
        continue;
      }
      const suivante = lignes[i + 1] ?? "";
      if (l.includes("|") && SEPARATEUR.test(suivante) && cellules(l).length === cellules(suivante).length) {
        const aligne = cellules(suivante).map(alignementDe);
        const rang = (r: string) => {
          const c = cellules(r);
          return aligne.map((_, n) => enLigne(c[n] ?? ""));
        };
        const corps: Inline[][][] = [];
        for (i += 2; i < lignes.length && !vide(lignes[i]) && !coupe(lignes[i]); i++) corps.push(rang(lignes[i]));
        dire({ t: "table", aligne, entete: rang(l), lignes: corps }, debut);
        continue;
      }
      const para = [l];
      let souligne: RegExpExecArray | null = null;
      for (i++; i < lignes.length && !vide(lignes[i]); i++) {
        if ((souligne = SOULIGNE.exec(lignes[i]))) break;
        if (coupe(lignes[i])) break;
        para.push(lignes[i]);
      }
      const texte = para.map((x) => x.replace(/^\s+/, "")).join("\n").trimEnd();
      if (souligne) {
        i++;
        dire(titre(souligne[1][0] === "=" ? 1 : 2, texte), debut);
      } else dire({ t: "p", inline: enLigne(texte) }, debut);
    }
  };
  const dedans = (lignes: string[]): Contenu[] => {
    const out: Contenu[] = [];
    lire(lignes, (b) => out.push(b));
    return out;
  };

  /** Une liste depuis la ligne `i` ; rend la ligne qui la suit. */
  const liste = (lignes: string[], i: number, dire: (b: Contenu) => void): number => {
    const genre = (puce: string) => (/\d/.test(puce) ? puce.at(-1)! : puce);
    const premiere = PUCE.exec(lignes[i])!;
    const elements: { coche: boolean | null; blocs: Contenu[] }[] = [];
    while (i < lignes.length) {
      const m = PUCE.exec(lignes[i]);
      if (!m || genre(m[2]) !== genre(premiere[2]) || TRAIT.test(lignes[i])) break;
      // Au-delà de quatre espaces, c'est du code dans l'élément.
      const espace = m[3].length > 4 || m[3] === "" ? 1 : m[3].length;
      const largeur = m[1].length + m[2].length + espace;
      const coche = COCHE.exec(m[4]);
      const corps = [lignes[i].slice(largeur).replace(coche ? COCHE : "", "")];
      for (i++; i < lignes.length; i++) {
        const l = lignes[i];
        if (vide(l)) {
          // Une ligne vide ne finit l'élément que si la suite n'est pas en retrait.
          let j = i;
          while (j < lignes.length && vide(lignes[j])) j++;
          if (j === lignes.length || retraitDe(lignes[j]) < largeur) {
            i = j;
            break;
          }
          corps.push("");
        } else if (retraitDe(l) >= largeur) corps.push(sansRetrait(l, largeur));
        else if (coupe(l)) break;
        else corps.push(l.trimStart());
      }
      elements.push({ coche: coche && coche[1] !== " ", blocs: dedans(corps) });
    }
    dire({ t: "liste", debut: /\d/.test(premiere[2]) ? parseInt(premiere[2]) : null, elements });
    return i;
  };
  return lire;
}

const retraitDe = (l: string): number => /^[ \t]*/.exec(l)![0].replaceAll("\t", "    ").length;
const sansRetrait = (l: string, n: number): string => {
  const espaces = /^[ \t]*/.exec(l)![0];
  return espaces.replaceAll("\t", "    ").slice(n) + l.slice(espaces.length);
};

export function lireDocument(source: string): BlocDoc[] {
  const lignes = source.replace(/^\ufeff/, "").split(/\r?\n/);
  const out: BlocDoc[] = [];
  let debut = 0;
  // Des réglages en tête du document, entre deux lignes « --- ».
  const fin = lignes[0] === "---" && !vide(lignes[1]) ? lignes.indexOf("---", 1) : -1;
  if (fin > 0) {
    out.push({ t: "code", lang: "yaml", text: lignes.slice(1, fin).join("\n"), ligne: 1 });
    debut = fin + 1;
  }
  creerLecteur()(lignes.slice(debut), (b, i) => out.push({ ...b, ligne: debut + i + 1 }));
  return out;
}
