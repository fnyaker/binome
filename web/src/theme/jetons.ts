// Lecture des jetons du thème (theme/jetons.css) et calculs de contraste.
//
// Le fichier de jetons reste la seule source : ce module le lit tel quel et
// sait évaluer les quelques formes qu'il emploie (hexadécimal, var(),
// light-dark(), color-mix() en sRGB). Il sert aux tests de contraste (COL-05)
// et à la correction d'un accent propre (COL-04).

import { tr } from "../langues/langue";

/** Couleur : canaux 0 à 255 (non arrondis), opacité 0 à 1. */
export interface Rgba {
  r: number;
  g: number;
  b: number;
  a: number;
}

export type NomTheme = "encre" | "papier";
export const THEMES: NomTheme[] = ["encre", "papier"];

const TRANSPARENT: Rgba = { r: 0, g: 0, b: 0, a: 0 };
// Le blanc pur, borne de l'éclaircissement (COL-22) : un calcul, pas une couleur d'interface.
const BLANC: Rgba = { r: 255, g: 255, b: 255, a: 1 };

/** Propriétés personnalisées du fichier, dans l'ordre, première définition
 * gardée (les redéfinitions des requêtes média sont ignorées). */
export function lireJetons(css: string): Map<string, string> {
  const jetons = new Map<string, string>();
  const source = css.replace(/\/\*[\s\S]*?\*\//g, "");
  for (const m of source.matchAll(/--([\w-]+)\s*:\s*([^;}]+)/g)) {
    if (!jetons.has(m[1])) jetons.set(m[1], m[2].trim().replace(/\s+/g, " "));
  }
  return jetons;
}

/** Arguments d'une fonction CSS, séparés aux virgules de premier niveau. */
export function separer(args: string): string[] {
  const parts: string[] = [];
  let profondeur = 0;
  let courant = "";
  for (const ch of args) {
    if (ch === "," && profondeur === 0) {
      parts.push(courant.trim());
      courant = "";
      continue;
    }
    if (ch === "(") profondeur++;
    if (ch === ")") profondeur--;
    courant += ch;
  }
  parts.push(courant.trim());
  return parts;
}

export function hex(valeur: string): Rgba {
  const m = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(valeur.trim());
  if (!m) throw new Error(tr("couleur illisible : {valeur}", { valeur }));
  const h = m[1].length === 3 ? [...m[1]].map((c) => c + c).join("") : m[1];
  return { r: parseInt(h.slice(0, 2), 16), g: parseInt(h.slice(2, 4), 16), b: parseInt(h.slice(4, 6), 16), a: 1 };
}

const octet = (v: number) =>
  Math.round(Math.min(255, Math.max(0, v)))
    .toString(16)
    .padStart(2, "0");

/** `#rrggbb` (l'opacité est ignorée). */
export function versHex(c: Rgba): string {
  return `#${octet(c.r)}${octet(c.g)}${octet(c.b)}`;
}

/** `p` (0 à 1) de `a` et le reste de `b`, comme `color-mix(in srgb, a p, b)`. */
export function melanger(a: Rgba, b: Rgba, p: number): Rgba {
  const alpha = a.a * p + b.a * (1 - p);
  if (alpha === 0) return { ...TRANSPARENT };
  const canal = (k: "r" | "g" | "b") => (a[k] * a.a * p + b[k] * b.a * (1 - p)) / alpha;
  return { r: canal("r"), g: canal("g"), b: canal("b"), a: alpha };
}

/** Pixels peints : `dessus` posé sur un `dessous` opaque. */
export function superposer(dessus: Rgba, dessous: Rgba): Rgba {
  return { ...melanger({ ...dessus, a: 1 }, dessous, dessus.a), a: 1 };
}

/** Luminance relative WCAG 2.1. */
export function luminance(c: Rgba): number {
  const lin = (v: number) => {
    const s = v / 255;
    // Stryker disable next-line EqualityOperator: les deux formules se rejoignent au seuil (0,0031308), < ou <= donnent la même valeur.
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b);
}

export function contraste(a: Rgba, b: Rgba): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/** Valeur d'une couleur des jetons dans un thème. */
export function evaluer(valeur: string, jetons: Map<string, string>, theme: NomTheme): Rgba {
  const v = valeur.trim();
  if (v === "transparent") return { ...TRANSPARENT };
  if (v.startsWith("#")) return hex(v);
  const f = /^([\w-]+)\(([\s\S]*)\)$/.exec(v);
  if (!f) throw new Error(tr("forme de couleur non prise en charge : {v}", { v }));
  const [, fonction, interieur] = f;
  const args = separer(interieur);
  if (fonction === "var") {
    const nom = args[0].slice(2);
    const brut = jetons.get(nom);
    if (brut === undefined) throw new Error(tr("jeton absent : {nom}", { nom }));
    return evaluer(brut, jetons, theme);
  }
  if (fonction === "light-dark") return evaluer(args[theme === "papier" ? 0 : 1], jetons, theme);
  if (fonction === "color-mix") {
    // color-mix(in srgb, A [p%], B [q%]) : sans pourcentage, le reste (ou moitié).
    const [x, y] = args.slice(1).map((a) => {
      const m = /\s(\d+(?:\.\d+)?)%$/.exec(a);
      return m ? { c: a.slice(0, m.index), p: Number(m[1]) / 100 } : { c: a, p: null };
    });
    const p = x.p ?? (y.p === null ? 0.5 : 1 - y.p);
    return melanger(evaluer(x.c, jetons, theme), evaluer(y.c, jetons, theme), p);
  }
  throw new Error(tr("forme de couleur non prise en charge : {v}", { v }));
}

/** Couleur du jeton `--nom` dans un thème. */
export function couleur(jetons: Map<string, string>, nom: string, theme: NomTheme): Rgba {
  return evaluer(`var(--${nom})`, jetons, theme);
}

/** Un accent choisi par l'humain : `#rrggbb`, seule forme acceptée (miroir
 * de `binome_store::settings::validate_accent`). */
export function estAccent(v: string | null | undefined): v is string {
  // Stryker disable next-line StringLiteral: toute chaîne de remplacement qui n'est pas #rrggbb donne le même refus.
  return /^#[0-9a-f]{6}$/i.test(v ?? "");
}

/** Un accent propre et ses deux faces corrigées (COL-03, COL-04). */
export interface AccentCorrige {
  /** Face « surface » : la couleur choisie, telle quelle. */
  surface: string;
  /** Texte posé sur la surface : le plus contrasté du sombre et du clair. */
  onAccent: string;
  /** Face « encre » (texte, focus, sélection) dans chaque thème. */
  encre: string;
  papier: string;
  /** L'encre a dû être corrigée : l'humain en est prévenu (COL-04). */
  ajuste: Record<NomTheme, boolean>;
}

const SEUIL_TEXTE = 4.5;
const SURFACES = ["ground", "surface-1", "surface-2"];

const multiplier = (c: Rgba, k: number): Rgba => ({
  r: Math.min(255, c.r * k),
  g: Math.min(255, c.g * k),
  b: Math.min(255, c.b * k),
  a: 1,
});

/** L'encre la plus proche de `c` qui atteint 4,5:1 sur toutes les surfaces
 * du thème : on multiplie les canaux pour garder la teinte (COL-22) ;
 * en sombre, si un canal mort l'empêche, on va vers le blanc par pas de 5 %. */
function encreLisible(c: Rgba, jetons: Map<string, string>, theme: NomTheme): Rgba {
  const surfaces = SURFACES.map((s) => couleur(jetons, s, theme));
  // Stryker disable next-line EqualityOperator: un contraste exactement égal à 4,5 n'arrive pas avec des couleurs sur 8 bits.
  const lisible = (x: Rgba) => surfaces.every((s) => contraste(hex(versHex(x)), s) >= SEUIL_TEXTE);
  const candidats: Rgba[] = [];
  if (theme === "papier") {
    // Stryker disable next-line EqualityOperator: le dernier pas (noir pur) n'est jamais atteint, ×0,05 suffit toujours sur Papier.
    for (let i = 0; i <= 20; i++) candidats.push(multiplier(c, 1 - i * 0.05));
  } else {
    // Stryker disable next-line EqualityOperator: le pas ×8 est aussi le point de départ du mélange vers le blanc qui suit.
    for (let i = 0; i <= 140; i++) candidats.push(multiplier(c, 1 + i * 0.05));
    const fort = multiplier(c, 8);
    // Stryker disable next-line EqualityOperator: le dernier pas (blanc pur) n'est jamais atteint, 95 % de blanc dépasse 4,5:1 sur Encre.
    for (let i = 1; i <= 20; i++) candidats.push(melanger(BLANC, fort, i * 0.05));
  }
  return candidats.find(lisible) ?? c;
}

export function corrigerAccent(accent: string, jetons: Map<string, string>): AccentCorrige {
  const surface = hex(accent);
  const sombre = jetons.get("encre-ground")!;
  const clair = jetons.get("papier-surface-1")!;
  // Stryker disable next-line EqualityOperator: une égalité exacte des deux contrastes n'arrive pas avec des couleurs sur 8 bits.
  const onAccent = contraste(hex(sombre), surface) >= contraste(hex(clair), surface) ? sombre : clair;
  const [encre, papier] = THEMES.map((t) => versHex(encreLisible(surface, jetons, t)));
  const propre = versHex(surface);
  return { surface: propre, onAccent, encre, papier, ajuste: { encre: encre !== propre, papier: papier !== propre } };
}
