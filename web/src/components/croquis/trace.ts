// Du geste au trait : adoucir ce que donne la main, n'en garder que les points
// utiles, et le dessiner.

import { type Forme, MAX_POINTS, type Point, type Style, epaisseur } from "../../croquis";

/** La longueur d'un morceau de courbe, et au plus combien entre deux points. */
const PAS = 4;
const MORCEAUX = 8;
/** L'écart qu'on ne voit pas, en unités de la feuille. */
const TOLERANCE = 0.3;
/** Ce que pèse la pression devant la place, pour choisir les points. */
const POIDS = 4;

const vers = (a: Point, b: Point, k: number): Point => {
  const m = (i: 0 | 1 | 2) => a[i]! + (b[i]! - a[i]!) * k;
  return a[2] === undefined || b[2] === undefined ? [m(0), m(1)] : [m(0), m(1), m(2)];
};

/** Passe une courbe par les milieux de ce que la main a donné : ni marches
 * d'escalier d'une souris, ni facettes d'un geste rapide. */
export function courber(l: Point[]): Point[] {
  if (l.length < 3) return l;
  const fait: Point[] = [l[0]];
  const fin = l.length - 2;
  for (let i = 1; i <= fin; i++) {
    const a = fait[fait.length - 1];
    const b = i === fin ? l[fin + 1] : vers(l[i], l[i + 1], 0.5);
    const long = Math.hypot(b[0] - a[0], b[1] - a[1]);
    const n = Math.min(MORCEAUX, Math.max(1, Math.ceil(long / PAS)));
    for (let k = 1; k <= n; k++) fait.push(vers(vers(a, l[i], k / n), vers(l[i], b, k / n), k / n));
  }
  return fait;
}

const appui = (p: Point) => (p[2] ?? 0) * POIDS;

/** L'écart de `p` au segment `a`-`b`, pression comprise. Un long trait le
 * demande des millions de fois : des nombres, sans tableau à chaque appel. */
function ecart(p: Point, a: Point, b: Point): number {
  const [sx, sy, sz] = [b[0] - a[0], b[1] - a[1], appui(b) - appui(a)];
  const [wx, wy, wz] = [p[0] - a[0], p[1] - a[1], appui(p) - appui(a)];
  const long = sx * sx + sy * sy + sz * sz;
  const k = long === 0 ? 0 : Math.max(0, Math.min(1, (wx * sx + wy * sy + wz * sz) / long));
  const [x, y, z] = [wx - k * sx, wy - k * sy, wz - k * sz];
  return Math.sqrt(x * x + y * y + z * z);
}

/** Ramer, Douglas et Peucker, sans récursion : un long trait déborderait la
 * pile. Rend, pour chaque point, la tolérance à partir de laquelle il part. */
function importances(l: Point[]): number[] {
  const out = l.map(() => 0);
  out[0] = out[l.length - 1] = Infinity;
  const reste = [{ de: 0, a: l.length - 1, max: Infinity }];
  for (let morceau = reste.pop(); morceau; morceau = reste.pop()) {
    const { de, a, max } = morceau;
    let [loin, ou] = [TOLERANCE, 0];
    for (let i = de + 1; i < a; i++) {
      const e = ecart(l[i], l[de], l[a]);
      if (e > loin) [loin, ou] = [e, i];
    }
    if (ou === 0) continue;
    // Il ne reste pas plus longtemps que celui qui a coupé le trait avant lui.
    out[ou] = Math.min(max, loin);
    reste.push({ de, a: ou, max: out[ou] }, { de: ou, a, max: out[ou] });
  }
  return out;
}

/** Les points utiles d'un trait : 2 000 au plus, à un écart qui ne se voit pas. */
export function simplifier(l: Point[]): Point[] {
  const tient = importances(l);
  const garder = (tolerance: number) => l.filter((_, i) => tient[i] > tolerance);
  let tolerance = TOLERANCE;
  let fait = garder(tolerance);
  while (fait.length > MAX_POINTS) fait = garder((tolerance *= 2));
  return fait;
}

// ---- Dessiner ------------------------------------------------------------------

const n = (x: number) => Math.round(x * 100) / 100;
const pt = (x: number, y: number) => `${n(x)} ${n(y)}`;

/** Le contour d'un trait au stylet : un rond à chaque point, un ruban entre
 * deux. Tous tournent dans le même sens : ils se couvrent sans se trouer. */
function contour(l: Point[], large: number): string {
  const rayon = (p: Point) => (large / 2) * (0.3 + 1.4 * p[2]!);
  let d = "";
  l.forEach((b, i) => {
    const r = rayon(b);
    d += `M${pt(b[0] - r, b[1])}a${pt(r, r)} 0 1 1 ${pt(2 * r, 0)}a${pt(r, r)} 0 1 1 ${pt(-2 * r, 0)}z`;
    const a = l[i - 1];
    const long = a ? Math.hypot(b[0] - a[0], b[1] - a[1]) : 0;
    if (long === 0) return;
    const [ux, uy] = [(b[1] - a[1]) / long, (a[0] - b[0]) / long];
    const q = rayon(a);
    d += `M${pt(a[0] + ux * q, a[1] + uy * q)}L${pt(b[0] + ux * r, b[1] + uy * r)}L${pt(b[0] - ux * r, b[1] - uy * r)}L${pt(a[0] - ux * q, a[1] - uy * q)}z`;
  });
  return d;
}

/** Ce qui se dessine : le tracé, et s'il se remplit au lieu de se suivre. */
export interface Dessin {
  d: string;
  plein: boolean;
}

export function dessiner(t: Exclude<Forme, { forme: "texte" }> & Style): Dessin {
  const large = epaisseur(t.epais);
  if (t.forme === "stylo") {
    if (t.points.every((p) => p[2] !== undefined)) return { d: contour(t.points, large), plein: true };
    const [a, ...suite] = t.points;
    // Un appui seul fait un point : un trait sans longueur ne se dessine pas partout.
    const points = suite.length ? suite : [[a[0] + 0.01, a[1]]];
    return { d: `M${pt(a[0], a[1])}${points.map((p) => `L${pt(p[0], p[1])}`).join("")}`, plein: false };
  }
  if ("largeur" in t) {
    if (t.forme === "rectangle") return { d: `M${pt(t.x, t.y)}h${n(t.largeur)}v${n(t.hauteur)}h${n(-t.largeur)}z`, plein: false };
    const r = pt(t.largeur / 2, t.hauteur / 2);
    return { d: `M${pt(t.x, t.y + t.hauteur / 2)}a${r} 0 1 1 ${pt(t.largeur, 0)}a${r} 0 1 1 ${pt(-t.largeur, 0)}z`, plein: false };
  }
  const ligne = `M${pt(t.x, t.y)}L${pt(t.x2, t.y2)}`;
  if (t.forme === "ligne") return { d: ligne, plein: false };
  // La pointe : deux traits à 30° du bout, plus courts sur une petite flèche.
  const [dx, dy] = [t.x - t.x2, t.y - t.y2];
  const pointe = Math.min(12 + 3 * large, Math.hypot(dx, dy) / 2);
  const bout = (angle: number) => {
    const a = Math.atan2(dy, dx) + angle;
    return pt(t.x2 + pointe * Math.cos(a), t.y2 + pointe * Math.sin(a));
  };
  return { d: `${ligne}M${bout(Math.PI / 6)}L${pt(t.x2, t.y2)}L${bout(-Math.PI / 6)}`, plein: false };
}
