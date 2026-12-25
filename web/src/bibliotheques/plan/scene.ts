// Une scène plane : des traits et des textes rangés par couches, tels qu'un
// lecteur de fichier (DXF, KiCad) les rend, et ce qu'on y fait : les dessiner,
// y trouver un point ou un objet. L'axe y descend, comme à l'écran.

import type { Boite, Vue } from "./vue";

export interface Couche {
  nom: string;
  /** Un jeton du thème (`text`, `serie-1`…) : jamais une couleur du fichier. */
  couleur: string;
  visible: boolean;
  /** 1 par défaut ; moins pour un aplat qui laisse voir ce qu'il couvre. */
  opacite?: number;
}
export interface Trait {
  couche: number;
  /** x, y, x, y… */
  points: number[];
  ferme?: boolean;
  /** Rempli au lieu d'être tracé. */
  plein?: boolean;
  /** Dans l'unité du dessin ; 0 ou absent : un trait fin à tout zoom. */
  largeur?: number;
  /** Ce que l'objet est (« R12 »), pour la sélection. */
  ref?: string;
}
export interface Texte {
  couche: number;
  texte: string;
  x: number;
  y: number;
  taille: number;
  /** En degrés, sens des aiguilles d'une montre. */
  angle?: number;
  ancre?: "start" | "center" | "end";
  ligne?: "alphabetic" | "middle" | "top";
  ref?: string;
}
export interface Scene {
  /** L'unité du dessin (« mm ») ; `null` : inconnue. */
  unite: string | null;
  couches: Couche[];
  traits: Trait[];
  textes: Texte[];
  /** Des points remarquables où une mesure s'accroche : x, y, x, y… */
  accroches: number[];
  /** Ce que le lecteur n'a pas su lire, en mots. */
  remarques: string[];
}

export const sceneVide = (): Scene => ({ unite: null, couches: [], traits: [], textes: [], accroches: [], remarques: [] });

const RAD = Math.PI / 180;
/** Un arc est une suite de segments : un tous les 4 degrés. */
const PAS_ARC = 4;

/** Les points d'un arc d'ellipse, de `a0` à `a1` degrés, grand axe tourné. */
export function arc(cx: number, cy: number, rx: number, ry: number, a0: number, a1: number, tourne = 0): number[] {
  const n = Math.max(2, Math.ceil(Math.abs(a1 - a0) / PAS_ARC));
  const [c, s] = [Math.cos(tourne * RAD), Math.sin(tourne * RAD)];
  return Array.from({ length: n + 1 }, (_, i) => {
    const a = (a0 + ((a1 - a0) * i) / n) * RAD;
    const [x, y] = [rx * Math.cos(a), ry * Math.sin(a)];
    return [cx + x * c - y * s, cy + x * s + y * c];
  }).flat();
}

/** Une transformation affine : x' = a·x + c·y + e, y' = b·x + d·y + f. */
export type Matrice = [a: number, b: number, c: number, d: number, e: number, f: number];
export const IDENTITE: Matrice = [1, 0, 0, 1, 0, 0];

/** Applique `n`, puis `m`. */
export const composer = (m: Matrice, n: Matrice): Matrice => [
  m[0] * n[0] + m[2] * n[1],
  m[1] * n[0] + m[3] * n[1],
  m[0] * n[2] + m[2] * n[3],
  m[1] * n[2] + m[3] * n[3],
  m[0] * n[4] + m[2] * n[5] + m[4],
  m[1] * n[4] + m[3] * n[5] + m[5],
];

export function transformer(m: Matrice, points: number[]): number[] {
  const out: number[] = [];
  for (let i = 0; i + 1 < points.length; i += 2) {
    const [x, y] = [points[i], points[i + 1]];
    out.push(m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
  }
  return out;
}

export const rotation = (degres: number): Matrice => {
  const [c, s] = [Math.cos(degres * RAD), Math.sin(degres * RAD)];
  return [c, s, -s, c, 0, 0];
};

/** La place d'un texte, à peu près : assez pour cadrer et choisir. */
function coinsTexte(t: Texte): number[] {
  const l = t.texte.length * t.taille * 0.6;
  const x = t.ancre === "center" ? -l / 2 : t.ancre === "end" ? -l : 0;
  const y = t.ligne === "middle" ? -t.taille / 2 : t.ligne === "top" ? 0 : -t.taille;
  const [a, b, c, d] = rotation(t.angle ?? 0);
  return transformer([a, b, c, d, t.x, t.y], [x, y, x + l, y, x + l, y + t.taille, x, y + t.taille]);
}

function etendre(b: Boite | null, points: number[], marge = 0): Boite | null {
  let r = b;
  for (let i = 0; i < points.length; i += 2) {
    const [x, y] = [points[i], points[i + 1]];
    const p: Boite = [x - marge, y - marge, x + marge, y + marge];
    r = r ? [Math.min(r[0], p[0]), Math.min(r[1], p[1]), Math.max(r[2], p[2]), Math.max(r[3], p[3])] : p;
  }
  return r;
}

/** La boîte de ce qui convient à `garder` ; `null` : rien. */
export function boite(scene: Scene, garder: (o: Trait | Texte) => boolean = () => true): Boite | null {
  let b: Boite | null = null;
  for (const t of scene.traits) if (garder(t)) b = etendre(b, t.points, (t.largeur ?? 0) / 2);
  for (const t of scene.textes) if (garder(t)) b = etendre(b, coinsTexte(t));
  return b;
}

/** Ce qui est sur une couche visible. */
export const visible = (scene: Scene) => (o: Trait | Texte) => scene.couches[o.couche].visible;

/** L'accroche la plus proche de (x, y), à `rayon` au plus. */
export function accrocher(scene: Scene, x: number, y: number, rayon: number): [number, number] | null {
  let mieux: [number, number] | null = null;
  let d = rayon;
  scene.accroches.forEach((ax, i) => {
    if (i % 2) return;
    const ay = scene.accroches[i + 1];
    const e = Math.hypot(ax - x, ay - y);
    if (e <= d) [mieux, d] = [[ax, ay], e];
  });
  return mieux;
}

/** L'objet nommé sous (x, y) : le plus petit dont la boîte le contient, avec
 * une tolérance. */
export function trouver(scene: Scene, x: number, y: number, tolerance: number): string | null {
  const boites = new Map<string, Boite>();
  const voir = visible(scene);
  const ajouter = (ref: string, points: number[], marge: number) =>
    boites.set(ref, etendre(boites.get(ref) ?? null, points, marge)!);
  for (const t of scene.traits) if (t.ref && voir(t)) ajouter(t.ref, t.points, (t.largeur ?? 0) / 2);
  for (const t of scene.textes) if (t.ref && voir(t)) ajouter(t.ref, coinsTexte(t), 0);
  let mieux: string | null = null;
  let aire = Number.POSITIVE_INFINITY;
  for (const [ref, [x0, y0, x1, y1]] of boites) {
    if (x < x0 - tolerance || x > x1 + tolerance || y < y0 - tolerance || y > y1 + tolerance) continue;
    const a = (x1 - x0) * (y1 - y0);
    if (a < aire) [mieux, aire] = [ref, a];
  }
  return mieux;
}

export interface Rendu {
  /** La valeur calculée d'un jeton du thème. */
  couleur(jeton: string): string;
  police: string;
  /** Les objets choisis : le reste s'efface un peu, eux se marquent. */
  choisis?: Set<string>;
  /** Pixels de l'écran par pixel CSS. */
  densite?: number;
}

/** Un groupe de traits de même allure, tracés d'un coup. */
interface Lot {
  couche: number;
  plein: boolean;
  largeur: number;
  choisi: boolean;
  chemin: Path2D;
}

/** Prépare le dessin d'une scène ; à refaire si la scène ou les choix changent,
 * pas quand la vue bouge. */
export function preparer(scene: Scene, choisis: Set<string> = new Set()): (ctx: CanvasRenderingContext2D, v: Vue, r: Rendu) => void {
  const lots = new Map<string, Lot>();
  const estChoisi = (o: Trait | Texte) => choisis.has(o.ref as string);
  for (const t of scene.traits) {
    if (t.points.length < 4) continue;
    const [plein, largeur, choisi] = [t.plein === true, t.largeur ?? 0, estChoisi(t)];
    const cle = `${t.couche} ${plein} ${largeur} ${choisi}`;
    let lot = lots.get(cle);
    if (!lot) lots.set(cle, (lot = { couche: t.couche, plein, largeur, choisi, chemin: new Path2D() }));
    lot.chemin.moveTo(t.points[0], t.points[1]);
    for (let i = 2; i < t.points.length; i += 2) lot.chemin.lineTo(t.points[i], t.points[i + 1]);
    if (t.ferme || plein) lot.chemin.closePath();
  }
  // Les couches dans leur ordre, les objets choisis par-dessus.
  const ordre = [...lots.values()].sort((a, b) => Number(a.choisi) - Number(b.choisi) || a.couche - b.couche);
  const quelquUn = scene.traits.some(estChoisi) || scene.textes.some(estChoisi);
  return (ctx, v, r) => {
    const d = r.densite ?? 1;
    ctx.setTransform(v.k * d, 0, 0, v.k * d, v.x * d, v.y * d);
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    const encre = (couche: number, choisi: boolean) => {
      ctx.globalAlpha = (quelquUn && !choisi ? 0.35 : 1) * (scene.couches[couche].opacite ?? 1);
      return r.couleur(choisi ? "accent-ink" : scene.couches[couche].couleur);
    };
    for (const l of ordre) {
      if (!scene.couches[l.couche].visible) continue;
      const teinte = encre(l.couche, l.choisi);
      if (l.plein) {
        ctx.fillStyle = teinte;
        ctx.fill(l.chemin, "evenodd");
      } else {
        ctx.strokeStyle = teinte;
        // Jamais plus fin qu'un pixel : sinon il disparaît de loin.
        ctx.lineWidth = Math.max(l.largeur, (l.choisi ? 2 : 1) / v.k);
        ctx.stroke(l.chemin);
      }
    }
    for (const t of scene.textes) {
      // Illisible de si loin : ne pas l'écrire allège le dessin.
      if (!scene.couches[t.couche].visible || t.taille * v.k < 2) continue;
      const [a, b, c, e] = rotation(t.angle ?? 0);
      ctx.setTransform(v.k * d * a, v.k * d * b, v.k * d * c, v.k * d * e, (t.x * v.k + v.x) * d, (t.y * v.k + v.y) * d);
      ctx.fillStyle = encre(t.couche, estChoisi(t));
      ctx.font = `100px ${r.police}`;
      ctx.scale(t.taille / 100, t.taille / 100);
      ctx.textAlign = t.ancre ?? "start";
      ctx.textBaseline = t.ligne ?? "alphabetic";
      ctx.fillText(t.texte, 0, 0);
    }
    ctx.globalAlpha = 1;
  };
}
