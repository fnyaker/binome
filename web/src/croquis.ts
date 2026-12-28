// La carte Croquis (docs/reperes.md § 6) : ce que porte sa feuille, lu et
// vérifié dans l'état de la carte comme le fait le moteur
// (crates/binome-core/src/croquis.rs), et les gestes sur ses formes.

import { tr } from "./langues/langue";

export const LARGEUR = 1200;
export const HAUTEUR = 800;
export const MAX_TRAITS = 5000;
export const MAX_POINTS = 2000;
export const MAX_TEXTE = 500;
const PREFIXE = "trait:";

export const COULEURS = [
  { id: "encre", nom: tr("Encre") },
  { id: "rouge", nom: tr("Rouge") },
  { id: "bleu", nom: tr("Bleu") },
  { id: "vert", nom: tr("Vert") },
  { id: "ambre", nom: tr("Ambre") },
] as const;
export type Couleur = (typeof COULEURS)[number]["id"];
/** La variable de croquis.css : la feuille se lit dans les deux thèmes. */
export const encreDe = (c: Couleur) => `var(--croquis-${c})`;

/** Sur la feuille : le trait, et la hauteur des lettres. */
export const epaisseur = (epais: boolean) => (epais ? 7 : 3);
export const corps = (epais: boolean) => (epais ? 44 : 28);
export const interligne = (epais: boolean) => corps(epais) * 1.2;

/** `x`, `y` et, au stylet, la pression de 0 à 1. */
export type Point = [number, number, number?];

export type Forme =
  | { forme: "stylo"; points: Point[] }
  | { forme: "ligne" | "fleche"; x: number; y: number; x2: number; y2: number }
  | { forme: "rectangle" | "ellipse"; x: number; y: number; largeur: number; hauteur: number }
  | { forme: "texte"; x: number; y: number; texte: string };

export interface Style {
  couleur: Couleur;
  epais: boolean;
}
export type Trait = Forme & Style & { id: string; ordre: number; auteur: string };

export function estCroquis(el: { manifeste?: unknown }): boolean {
  return (el.manifeste as { croquis?: unknown } | null | undefined)?.croquis === true;
}

/** L'image du projet sous le dessin ; vide : aucune. */
export function fondDe(el: { parametres?: unknown }): string {
  const f = (el.parametres as { fond?: unknown } | null | undefined)?.fond;
  return typeof f === "string" ? f.trim() : "";
}

export const cleTrait = (id: string) => PREFIXE + id;
export const idTrait = (cle: string) => (cle.startsWith(PREFIXE) ? cle.slice(PREFIXE.length) : null);

// ---- Lire et écrire ----------------------------------------------------------

/** Sur la feuille ou tout près. */
const place = (n: unknown, taille: number): n is number => typeof n === "number" && n >= -taille && n <= 2 * taille;
const nombre = (s: string | undefined) => (s ? Number(s) : NaN);

function lirePoints(texte: unknown): Point[] | null {
  if (typeof texte !== "string") return null;
  const l = texte.split(" ");
  if (l.length > MAX_POINTS) return null;
  const points: Point[] = [];
  for (const brut of l) {
    const [x, y, p] = brut.split(",").map(nombre);
    if (!place(x, LARGEUR) || !place(y, HAUTEUR)) return null;
    points.push(p >= 0 && p <= 1 ? [x, y, p] : [x, y]);
  }
  return points;
}

function lireForme(v: Record<string, unknown>): Forme | null {
  const { forme, x, y, x2, y2, largeur, hauteur, texte } = v;
  if (forme === "stylo") {
    const points = lirePoints(v.points);
    return points && { forme, points };
  }
  if (!place(x, LARGEUR) || !place(y, HAUTEUR)) return null;
  if (forme === "ligne" || forme === "fleche") {
    return place(x2, LARGEUR) && place(y2, HAUTEUR) ? { forme, x, y, x2, y2 } : null;
  }
  if (forme === "rectangle" || forme === "ellipse") {
    const bonne = place(largeur, LARGEUR) && place(hauteur, HAUTEUR) && largeur > 0 && hauteur > 0;
    return bonne ? { forme, x, y, largeur, hauteur } : null;
  }
  const lisible = forme === "texte" && typeof texte === "string" && texte.trim() !== "" && [...texte].length <= MAX_TEXTE;
  return lisible ? { forme, x, y, texte } : null;
}

/** Le trait que dit cette valeur de l'état ; `null` : ce n'en est pas un.
 * L'état d'une carte s'écrit de partout. */
export function lireTrait(id: string, valeur: unknown): Trait | null {
  if (typeof valeur !== "object" || valeur === null) return null;
  const v = valeur as Record<string, unknown>;
  const f = lireForme(v);
  return (
    f && {
      ...f,
      id,
      couleur: COULEURS.find((c) => c.id === v.couleur)?.id ?? "encre",
      epais: v.epaisseur === "epais",
      ordre: Number.isFinite(v.ordre) ? (v.ordre as number) : 0,
      auteur: typeof v.auteur === "string" ? v.auteur : "",
    }
  );
}

/** Du fond au devant, comme le moteur ; 5 000 au plus. */
export const ranger = (l: Trait[]): Trait[] =>
  [...l].sort((a, b) => a.ordre - b.ordre || (a.id < b.id ? -1 : 1)).slice(0, MAX_TRAITS);

const rond = (n: number) => Math.round(n * 10) / 10;

/** Ce que garde l'état : les points tiennent dans un texte, court. */
export function valeurDe({ id: _, epais, ...t }: Trait): Record<string, unknown> {
  const commun = { epaisseur: epais ? "epais" : "fin" };
  if (t.forme === "stylo") {
    const points = t.points.map(([x, y, p]) => [rond(x), rond(y), ...(p === undefined ? [] : [Math.round(p * 100) / 100])].join(","));
    return { ...t, ...commun, points: points.join(" ") };
  }
  const nombres = Object.entries(t).map(([k, v]) => [k, typeof v === "number" && k !== "ordre" ? rond(v) : v]);
  return { ...Object.fromEntries(nombres), ...commun };
}

// ---- Les formes sur la feuille ------------------------------------------------

/** La largeur d'une ligne de texte ; la page la mesure pour de bon. */
export type Mesurer = (ligne: string, epais: boolean) => number;
export const estimer: Mesurer = (ligne, epais) => ligne.length * corps(epais) * 0.47;

export interface Boite {
  x: number;
  y: number;
  l: number;
  h: number;
}

const autour = (points: Point[]): Boite => {
  // Sans `Math.min(...)` : un trait a jusqu'à 2 000 points.
  let [x, y, x2, y2] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const [a, b] of points) {
    [x, y, x2, y2] = [Math.min(x, a), Math.min(y, b), Math.max(x2, a), Math.max(y2, b)];
  }
  return { x, y, l: x2 - x, h: y2 - y };
};

export function boite(t: Forme & Style, mesurer: Mesurer = estimer): Boite {
  switch (t.forme) {
    case "stylo":
      return autour(t.points);
    case "ligne":
    case "fleche":
      return autour([
        [t.x, t.y],
        [t.x2, t.y2],
      ]);
    case "texte": {
      const lignes = t.texte.split("\n");
      const l = Math.max(...lignes.map((x) => mesurer(x, t.epais)));
      return { x: t.x, y: t.y, l, h: lignes.length * interligne(t.epais) };
    }
    default:
      return { x: t.x, y: t.y, l: t.largeur, h: t.hauteur };
  }
}

/** Le bord de la forme, en segments. */
function bord(t: Forme & Style, mesurer: Mesurer): Point[] {
  if (t.forme === "stylo") return t.points;
  if (t.forme === "ligne" || t.forme === "fleche")
    return [
      [t.x, t.y],
      [t.x2, t.y2],
    ];
  const { x, y, l, h } = boite(t, mesurer);
  if (t.forme === "ellipse")
    return Array.from({ length: 33 }, (_, i) => {
      const a = (i * Math.PI) / 16;
      return [x + (l / 2) * (1 + Math.cos(a)), y + (h / 2) * (1 + Math.sin(a))];
    });
  return [
    [x, y],
    [x + l, y],
    [x + l, y + h],
    [x, y + h],
    [x, y],
  ];
}

const dedans = (b: Boite, [x, y]: Point, marge = 0) =>
  x >= b.x - marge && x <= b.x + b.l + marge && y >= b.y - marge && y <= b.y + b.h + marge;

/** La distance de `p` au segment `a`-`b`. */
export function distance(p: Point, a: Point, b: Point): number {
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  const long = dx * dx + dy * dy;
  const k = long === 0 ? 0 : Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / long));
  return Math.hypot(p[0] - a[0] - k * dx, p[1] - a[1] - k * dy);
}

/** De quel côté de `a`-`b` est `p`. */
const cote = (p: Point, a: Point, b: Point) => Math.sign((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]));

function entre(a: Point, b: Point, c: Point, d: Point): number {
  if (cote(a, c, d) * cote(b, c, d) < 0 && cote(c, a, b) * cote(d, a, b) < 0) return 0;
  return Math.min(distance(a, c, d), distance(b, c, d), distance(c, a, b), distance(d, a, b));
}

/** Le geste de `a` à `b` passe-t-il sur la forme, à `rayon` près ? Un texte se
 * touche partout ; un rectangle, sur son bord. */
export function touche(t: Forme & Style, a: Point, b: Point, rayon: number, mesurer: Mesurer = estimer): boolean {
  const bo = boite(t, mesurer);
  const marge = rayon + epaisseur(t.epais) / 2;
  const geste = autour([a, b]);
  // Loin de sa boîte : inutile de regarder ses points.
  if (geste.x > bo.x + bo.l + marge || geste.x + geste.l < bo.x - marge) return false;
  if (geste.y > bo.y + bo.h + marge || geste.y + geste.h < bo.y - marge) return false;
  if (t.forme === "texte" && dedans(bo, b)) return true;
  const l = bord(t, mesurer);
  return l.some((p, i) => entre(a, b, l[Math.max(0, i - 1)], p) <= marge);
}

/** La forme sous `p`, celle de devant d'abord ; à défaut, celle qui l'entoure. */
export function viser(traits: Trait[], p: Point, rayon: number, mesurer: Mesurer = estimer): Trait | null {
  const surBord = traits.findLast((t) => touche(t, p, p, rayon, mesurer));
  const autourDe = (t: Trait) => (t.forme === "rectangle" || t.forme === "ellipse") && dedans(boite(t), p);
  return surBord ?? traits.findLast(autourDe) ?? null;
}

// ---- Déplacer, étirer, poser --------------------------------------------------

const serrer = (n: number, min: number, max: number) => Math.max(min, Math.min(max, n));
/** Ramène un point sur la feuille. */
export const borner = ([x, y, p]: Point): Point => {
  const [a, b] = [serrer(x, 0, LARGEUR), serrer(y, 0, HAUTEUR)];
  return p === undefined ? [a, b] : [a, b, p];
};

/** La forme déplacée, sans qu'elle sorte de la feuille. */
export function deplacer<T extends Forme & Style>(t: T, dx: number, dy: number, mesurer: Mesurer = estimer): T {
  const b = boite(t, mesurer);
  const [x, y] = [serrer(dx, -b.x, Math.max(-b.x, LARGEUR - b.x - b.l)), serrer(dy, -b.y, Math.max(-b.y, HAUTEUR - b.y - b.h))];
  if (t.forme === "stylo") return { ...t, points: t.points.map(([a, c, ...p]) => [a + x, c + y, ...p] as Point) };
  const bouge = { ...t, x: t.x + x, y: t.y + y };
  return "x2" in t ? { ...bouge, x2: t.x2 + x, y2: t.y2 + y } : bouge;
}

/** Le plus petit côté d'une forme. */
export const COTE_MIN = 5;

/** Un trait de stylo et un texte n'ont pas de coin à tirer. */
export const etirable = (t: Forme) => t.forme !== "stylo" && t.forme !== "texte";

/** Tire le bout d'une flèche ou le coin en bas à droite d'un rectangle. */
export function etirer<T extends Forme>(t: T, dx: number, dy: number): T {
  if (t.forme === "ligne" || t.forme === "fleche") {
    const [x2, y2] = borner([t.x2 + dx, t.y2 + dy]);
    return Math.hypot(x2 - t.x, y2 - t.y) < COTE_MIN ? t : { ...t, x2, y2 };
  }
  if (t.forme === "rectangle" || t.forme === "ellipse") {
    const cote = (n: number, reste: number) => serrer(n, COTE_MIN, Math.max(COTE_MIN, reste));
    return { ...t, largeur: cote(t.largeur + dx, LARGEUR - t.x), hauteur: cote(t.hauteur + dy, HAUTEUR - t.y) };
  }
  return t;
}

/** La flèche ou le rectangle tracé de `a` à `b` ; `null` : trop petit, c'était un
 * appui. */
export function tracer(forme: "fleche" | "rectangle", a: Point, b: Point): Forme | null {
  if (forme === "fleche") return Math.hypot(b[0] - a[0], b[1] - a[1]) < COTE_MIN ? null : { forme, x: a[0], y: a[1], x2: b[0], y2: b[1] };
  const { x, y, l, h } = autour([a, b]);
  return l < COTE_MIN || h < COTE_MIN ? null : { forme, x, y, largeur: l, hauteur: h };
}

/** Ce que pose le clavier autour de `[x, y]` ; au stylo, une ligne. */
export function poser(outil: "stylo" | "fleche" | "rectangle", [x, y]: Point): Forme {
  if (outil === "rectangle") return { forme: outil, x: x - 100, y: y - 60, largeur: 200, hauteur: 120 };
  return { forme: outil === "stylo" ? "ligne" : outil, x: x - 80, y, x2: x + 80, y2: y };
}

/** Coupe aux espaces les lignes plus larges que `place`. Un mot trop long reste
 * entier. */
export function replier(texte: string, epais: boolean, place: number, mesurer: Mesurer = estimer): string {
  const plier = (ligne: string) =>
    ligne.split(" ").reduce((fait, mot) => {
      const essai = `${fait} ${mot}`;
      return mesurer(essai.slice(essai.lastIndexOf("\n") + 1), epais) <= place ? essai : `${fait}\n${mot}`;
    });
  return texte.split("\n").map(plier).join("\n");
}

// ---- Dire --------------------------------------------------------------------

const NOMS = {
  stylo: tr("Trait"),
  ligne: tr("Ligne"),
  fleche: tr("Flèche"),
  rectangle: tr("Rectangle"),
  ellipse: tr("Ellipse"),
  texte: tr("Texte"),
} as const;

/** Le tiers de la feuille où elle est : de haut en bas, puis de gauche à droite. */
const LIEUX = [
  [tr("en haut à gauche"), tr("en haut"), tr("en haut à droite")],
  [tr("au milieu à gauche"), tr("au milieu"), tr("au milieu à droite")],
  [tr("en bas à gauche"), tr("en bas"), tr("en bas à droite")],
] as const;

/** Une forme pour qui n'en voit rien : ce qu'elle est et où. */
export function direTrait(t: Forme & Style): string {
  const { x, y, l, h } = boite(t);
  const [cx, cy] = [(x + l / 2) / LARGEUR, (y + h / 2) / HAUTEUR];
  const tiers = (c: number) => (c < 1 / 3 ? 0 : c < 2 / 3 ? 1 : 2);
  const ou = LIEUX[tiers(cy)][tiers(cx)];
  const quoi = t.forme === "texte" ? tr("Texte « {texte} »", { texte: t.texte.replaceAll("\n", " ") }) : NOMS[t.forme];
  const couleur = t.couleur === "encre" ? "" : `, ${COULEURS.find((c) => c.id === t.couleur)!.nom.toLowerCase()}`;
  return `${quoi}${couleur}, ${ou}`;
}
