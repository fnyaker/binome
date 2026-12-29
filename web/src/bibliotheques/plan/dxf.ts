// Un lecteur de DXF en texte : les entités planes courantes, les blocs et les
// couches, en une scène (scene.ts). L'axe y du DXF monte : il est retourné.

import { traducteur } from "../../langues/petit";
import en from "./plan.en.json";
import { type Couche, IDENTITE, type Matrice, type Scene, arc, composer, rotation, sceneVide, transformer } from "./scene";

const { texte: dire, accord } = traducteur({ en });

/** Une entité : son type, ses valeurs par code, et ses sommets s'il y en a. */
interface Entite {
  type: string;
  codes: [number, string][];
  sommets?: Entite[];
}
interface Bloc {
  base: [number, number];
  entites: Entite[];
}

/** $INSUNITS : l'unité du dessin. */
const UNITES: Record<string, string> = { 4: "mm", 5: "cm", 6: "m", 7: "km", 13: "µm", 14: "dm" };

function uniteDe(code: number): string | null {
  if (code === 1) return dire("po");
  return code === 2 ? dire("pi") : UNITES[code] ?? null;
}

/** Les sept premières couleurs d'AutoCAD, dans celles du thème. */
const ACI: Record<number, string> = { 1: "serie-8", 2: "serie-4", 3: "serie-6", 4: "serie-3", 5: "serie-1", 6: "serie-5" };
/** La teinte des couleurs 10 à 249 : 24 pas de 15 degrés depuis le rouge. */
const TEINTES: [jusqua: number, jeton: string][] = [
  [15, "serie-8"], [45, "serie-2"], [75, "serie-4"], [150, "serie-6"], [195, "serie-3"], [255, "serie-1"], [285, "serie-7"], [345, "serie-5"], [360, "serie-8"],
];

/** Le jeton du thème le plus proche d'une couleur du fichier. */
export function jetonAci(aci: number): string {
  const n = Math.abs(aci);
  if (n >= 10 && n < 250) {
    const teinte = (Math.floor(n / 10) - 1) * 15;
    return TEINTES.find(([jusqua]) => teinte < jusqua)![1];
  }
  return ACI[n] ?? (n === 8 || n === 9 || (n >= 250 && n < 255) ? "text-dim" : "text");
}

const seul = (e: Entite, code: number): string | undefined => e.codes.find(([c]) => c === code)?.[1];
const num = (e: Entite, code: number, defaut = 0): number => {
  const v = Number(seul(e, code));
  return Number.isNaN(v) ? defaut : v;
};
/** Le nom d'un bloc : la casse n'y compte pas. */
// Stryker disable next-line MethodExpression: en capitales, ce serait pareil.
const bloque = (e: Entite) => String(seul(e, 2)).toLowerCase();
const tous = (e: Entite, code: number): number[] => e.codes.filter(([c]) => c === code).map(([, v]) => Number(v));

/** Les paires code et valeur du fichier. */
function paires(texte: string): [number, string][] {
  const lignes = texte.split(/\r\n|\r|\n/);
  // Stryker disable next-line ArrayDeclaration: une paire dont le code n'est pas un nombre n'est jamais lue.
  const out: [number, string][] = [];
  for (let i = 0; i + 1 < lignes.length; i += 2) {
    const code = Number(lignes[i]);
    if (lignes[i].trim() === "" || !Number.isInteger(code)) throw new Error(dire("DXF illisible à la ligne {n} : un code de groupe est attendu.", { n: i + 1 }));
    out.push([code, lignes[i + 1].trim()]);
  }
  return out;
}

/** Découpe une suite de paires en entités, les sommets avec leur polyligne. */
function entites(p: [number, string][]): Entite[] {
  const out: Entite[] = [];
  let e: Entite | undefined;
  for (const [code, v] of p) {
    if (code !== 0) {
      e?.codes.push([code, v]);
      continue;
    }
    // Stryker disable next-line ArrayDeclaration: une paire dont le code n'est pas un nombre n'est jamais lue.
    e = { type: v, codes: [] };
    if (v === "VERTEX") out.at(-1)?.sommets?.push(e);
    else if (v !== "SEQEND") out.push(e);
    if (v === "POLYLINE") e.sommets = [];
  }
  return out;
}

/** Une polyligne dont certains côtés sont des arcs (« bulge »). */
export function polyligne(sommets: [x: number, y: number, courbure: number][], fermee: boolean): number[] {
  const out: number[] = [];
  const n = sommets.length;
  sommets.forEach(([x, y, b], i) => {
    out.push(x, y);
    // Stryker disable next-line ConditionalExpression: droit, l'arc n'a pas de point entre ses bouts.
    if (b === 0 || (!fermee && i === n - 1)) return;
    const [x2, y2] = sommets[(i + 1) % n];
    // La courbure est la tangente du quart de l'angle ; positive : à gauche.
    const angle = 4 * Math.atan(b);
    const corde = Math.hypot(x2 - x, y2 - y);
    // Stryker disable next-line ConditionalExpression: sans longueur, l'arc n'a pas de point entre ses bouts.
    if (corde === 0) return;
    const r = corde / 2 / Math.sin(angle / 2);
    const h = r * Math.cos(angle / 2);
    const cx = (x + x2) / 2 - ((y2 - y) / corde) * h;
    const cy = (y + y2) / 2 + ((x2 - x) / corde) * h;
    const a0 = (Math.atan2(y - cy, x - cx) * 180) / Math.PI;
    const pts = arc(cx, cy, Math.abs(r), Math.abs(r), a0, a0 + (angle * 180) / Math.PI);
    out.push(...pts.slice(2, -2));
  });
  return out;
}

/** Une B-spline (poids facultatifs), par l'algorithme de De Boor. */
export function spline(degre: number, noeuds: number[], points: [number, number][], poids: number[]): number[] {
  const n = points.length;
  if (n < 2 || noeuds.length < n + degre + 1) return points.flat();
  const [debut, fin] = [noeuds[degre], noeuds[n]];
  const pas = Math.min(2000, 12 * (n - 1));
  const out: number[] = [];
  for (let s = 0; s <= pas; s++) {
    const t = debut + ((fin - debut) * s) / pas;
    let k = degre;
    // Stryker disable next-line EqualityOperator: sur un nœud, les deux morceaux donnent le même point.
    while (k < n - 1 && t >= noeuds[k + 1]) k++;
    const d = Array.from({ length: degre + 1 }, (_, j) => {
      const i = k - degre + j;
      const w = poids[i] || 1;
      return [points[i][0] * w, points[i][1] * w, w];
    });
    for (let r = 1; r <= degre; r++) {
      for (let j = degre; j >= r; j--) {
        const i = k - degre + j;
        const large = noeuds[i + degre - r + 1] - noeuds[i];
        const a = large === 0 ? 0 : (t - noeuds[i]) / large;
        d[j] = d[j].map((x, c) => (1 - a) * d[j - 1][c] + a * x);
      }
    }
    const [x, y, w] = d[degre];
    out.push(x / w, y / w);
  }
  return out;
}

/** Le texte d'un MTEXT sans ses mises en forme, une ligne par paragraphe. */
export const texteMtext = (t: string): string[] =>
  t
    .replace(/\\P/g, "\n")
    .replace(/\\S([^;^/#]*)[\^/#]([^;]*);/g, "$1/$2")
    .replace(/\\[ACcFfHhQTWp][^;\\]*;/g, "")
    .replace(/\\[LlOoKkNX]/g, "")
    .replace(/\\~/g, " ")
    .replace(/\\U\+([0-9A-Fa-f]{4})/g, (_, h: string) => String.fromCharCode(Number.parseInt(h, 16)))
    .replace(/(?<!\\)[{}]/g, "")
    .replace(/\\([\\{}])/g, "$1")
    .split("\n");

const speciaux = (t: string) => t.replace(/%%d/gi, "°").replace(/%%p/gi, "±").replace(/%%c/gi, "⌀").replace(/%%[uo]/gi, "");

/** Un bloc peut en contenir un autre : pas sans fin. */
const PROFONDEUR = 12;
const MAX_TRAITS = 400_000;

/** Lit un DXF ; lève une erreur en français. */
export function lireDxf(texte: string, maxTraits = MAX_TRAITS): Scene {
  if (texte.startsWith("AutoCAD Binary DXF")) throw new Error(dire("Ce DXF est binaire : enregistre-le en DXF texte (ASCII)."));
  const sections = new Map<string, [number, string][]>();
  let courante: [number, string][] | null = null;
  const p = paires(texte);
  for (let i = 0; i < p.length; i++) {
    const [code, v] = p[i];
    if (code === 0 && v === "SECTION") {
      // Stryker disable next-line ArrayDeclaration: une paire dont le code n'est pas un nombre n'est jamais lue.
      courante = [];
      sections.set(String(p[i + 1]?.[1]), courante);
      i++;
    } else if (code === 0 && v === "ENDSEC") courante = null;
    else courante?.push(p[i]);
  }
  if (!sections.has("ENTITIES")) throw new Error(dire("Ce fichier n'est pas un DXF lisible : il n'a pas de section ENTITIES."));

  const scene = sceneVide();
  // Stryker disable next-line ArrayDeclaration: une paire dont le code n'est pas un nombre n'est jamais lue.
  const section = (nom: string) => sections.get(nom) ?? [];
  // La valeur suit le nom de la variable.
  const avant = section("HEADER").findIndex(([c, v]) => c === 9 && v === "$INSUNITS");
  const unite = avant < 0 ? undefined : section("HEADER")[avant + 1];
  scene.unite = uniteDe(Number(unite?.[1]));

  const rangs = new Map<string, number>();
  const couche = (nom: string, valeurs?: Partial<Couche>): number => {
    let i = rangs.get(nom.toLowerCase());
    if (i === undefined) {
      i = scene.couches.push({ nom, couleur: "text", visible: true }) - 1;
      rangs.set(nom.toLowerCase(), i);
    }
    Object.assign(scene.couches[i], valeurs);
    return i;
  };
  for (const e of entites(section("TABLES"))) {
    if (e.type !== "LAYER") continue;
    const couleur = num(e, 62, 7);
    // Une couleur négative : couche éteinte ; le bit 1 : gelée.
    couche(seul(e, 2) ?? "0", { couleur: jetonAci(couleur), visible: couleur >= 0 && (num(e, 70) & 1) === 0 });
  }

  const blocs = new Map<string, Bloc>();
  let bloc: Bloc | null = null;
  for (const e of entites(section("BLOCKS"))) {
    if (e.type === "BLOCK") {
      bloc = { base: [num(e, 10), num(e, 20)], entites: [] };
      blocs.set(bloque(e), bloc);
    } else if (e.type === "ENDBLK") bloc = null;
    else bloc?.entites.push(e);
  }

  const ignorees = new Map<string, number>();
  let coupe = false;

  const poser = (e: Entite, m: Matrice, parente: number | null, niveau: number) => {
    // Une présentation (l'espace papier) n'est pas le dessin.
    if (num(e, 67) === 1 || num(e, 60) === 1) return;
    const nom = seul(e, 8) ?? "0";
    // Dans un bloc, la couche 0 est celle de l'insertion.
    const c = nom === "0" && parente !== null ? parente : couche(nom);
    const trait = (points: number[], plus: { ferme?: boolean; plein?: boolean } = {}) => {
      if (scene.traits.length >= maxTraits) coupe = true;
      else scene.traits.push({ couche: c, points: transformer(m, points), ...plus });
    };
    const accroche = (...points: number[]) => scene.accroches.push(...transformer(m, points));
    const [x, y] = [num(e, 10), num(e, 20)];
    // Une extrusion vers le bas : le dessin est vu en miroir.
    if (num(e, 230, 1) < 0 && !["LINE", "INSERT", "ELLIPSE", "SPLINE", "POINT"].includes(e.type)) m = composer(m, [-1, 0, 0, 1, 0, 0]);
    switch (e.type) {
      case "LINE": {
        const l = [x, y, num(e, 11), num(e, 21)];
        trait(l);
        return accroche(...l);
      }
      case "CIRCLE":
      case "ARC": {
        const r = num(e, 40);
        const cercle = e.type === "CIRCLE";
        const a0 = cercle ? 0 : num(e, 50);
        let a1 = cercle ? 360 : num(e, 51);
        if (a1 <= a0) a1 += 360;
        const pts = arc(x, y, r, r, a0, a1);
        trait(pts);
        return accroche(x, y, ...(cercle ? [x + r, y, x, y + r, x - r, y, x, y - r] : [...pts.slice(0, 2), ...pts.slice(-2)]));
      }
      case "ELLIPSE": {
        const [gx, gy] = [num(e, 11), num(e, 21)];
        const grand = Math.hypot(gx, gy);
        const deg = 180 / Math.PI;
        const a0 = num(e, 41) * deg;
        let a1 = num(e, 42, 2 * Math.PI) * deg;
        if (a1 <= a0) a1 += 360;
        trait(arc(x, y, grand, grand * num(e, 40, 1), a0, a1, Math.atan2(gy, gx) * deg));
        return accroche(x, y);
      }
      case "LWPOLYLINE":
      case "POLYLINE": {
        const sommets: [number, number, number][] = [];
        if (e.sommets) {
          // Les points de contrôle d'une courbe lissée ne sont pas sur elle.
          for (const s of e.sommets) if ((num(s, 70) & 16) === 0) sommets.push([num(s, 10), num(s, 20), num(s, 42)]);
        } else {
          for (const [code, v] of e.codes) {
            if (code === 10) sommets.push([Number(v), 0, 0]);
            else if (code === 20 && sommets.length) sommets.at(-1)![1] = Number(v);
            else if (code === 42 && sommets.length) sommets.at(-1)![2] = Number(v);
          }
        }
        if (sommets.length < 2) return;
        const ferme = (num(e, 70) & 1) === 1;
        trait(polyligne(sommets, ferme), { ferme });
        return accroche(...sommets.flatMap(([a, b]) => [a, b]));
      }
      case "SPLINE": {
        const ys = tous(e, 20);
        const points = tous(e, 10).map((a, i): [number, number] => [a, ys[i]]);
        const [xf, yf] = [tous(e, 11), tous(e, 21)];
        const pts = points.length ? spline(num(e, 71, 3), tous(e, 40), points, tous(e, 41)) : xf.flatMap((a, i) => [a, yf[i]]);
        if (pts.length < 4) return;
        trait(pts);
        return accroche(...pts.slice(0, 2), ...pts.slice(-2));
      }
      case "SOLID":
      case "TRACE":
      case "3DFACE": {
        const [a, b, d] = [[num(e, 11), num(e, 21)], [num(e, 12), num(e, 22)], [num(e, 13, num(e, 12)), num(e, 23, num(e, 22))]];
        // Un SOLID donne ses coins en zigzag.
        const coins = e.type === "3DFACE" ? [x, y, ...a, ...b, ...d] : [x, y, ...a, ...d, ...b];
        return trait(coins, { ferme: true, plein: e.type !== "3DFACE" });
      }
      case "POINT":
        return accroche(x, y);
      case "TEXT":
      case "ATTRIB":
      case "MTEXT": {
        const taille = num(e, 40, 1);
        const h = num(e, 72);
        const vert = num(e, 73);
        const multi = e.type === "MTEXT";
        const brut = multi ? e.codes.filter(([k]) => k === 3 || k === 1).map(([, v]) => v).join("") : (seul(e, 1) ?? "");
        const lignes = multi ? texteMtext(speciaux(brut)) : [speciaux(brut)];
        // Aligné : le second point fait foi.
        const second = !multi && (h !== 0 || vert !== 0) && seul(e, 11) !== undefined;
        const attache = multi ? num(e, 71, 1) : 0;
        const ancre = (["start", "center", "end"] as const)[multi ? (attache - 1) % 3 : h === 4 ? 1 : h] ?? "start";
        const ligne = multi
          ? (["top", "middle", "alphabetic"] as const)[Math.floor((attache - 1) / 3)]
          : (["alphabetic", "alphabetic", "middle", "top"] as const)[h === 4 ? 2 : vert];
        const angle = multi && seul(e, 11) !== undefined ? (Math.atan2(num(e, 21), num(e, 11)) * 180) / Math.PI : num(e, 50);
        const la = composer(m, composer([1, 0, 0, 1, second ? num(e, 11) : x, second ? num(e, 21) : y], rotation(angle)));
        const echelle = Math.hypot(la[2], la[3]);
        const interligne = taille * 1.6;
        const saut = ligne === "top" ? 0 : ligne === "middle" ? ((lignes.length - 1) * interligne) / 2 : (lignes.length - 1) * interligne;
        lignes.forEach((texte, i) => {
          if (!texte.trim()) return;
          const [tx, ty] = transformer(la, [0, saut - i * interligne]);
          scene.textes.push({
            couche: c, texte, x: tx, y: ty, taille: taille * echelle, ancre, ligne,
            angle: (Math.atan2(la[1], la[0]) * 180) / Math.PI,
          });
        });
        return;
      }
      case "INSERT":
      case "DIMENSION": {
        const b = blocs.get(bloque(e));
        if (!b || niveau >= PROFONDEUR) return;
        // Une cote est un bloc déjà placé.
        const cote = e.type === "DIMENSION";
        const [sx, sy] = cote ? [1, 1] : [num(e, 41, 1), num(e, 42, 1)];
        const place: Matrice = cote ? IDENTITE : composer([1, 0, 0, 1, x, y], rotation(num(e, 50)));
        const miroir: Matrice = !cote && num(e, 230, 1) < 0 ? [-1, 0, 0, 1, 0, 0] : IDENTITE;
        const [colonnes, rangees] = cote ? [1, 1] : [Math.max(1, num(e, 70, 1)), Math.max(1, num(e, 71, 1))];
        for (let i = 0; i < colonnes * rangees && !coupe; i++) {
          const decale: Matrice = [sx, 0, 0, sy, (i % colonnes) * num(e, 44) - b.base[0] * sx, Math.floor(i / colonnes) * num(e, 45) - b.base[1] * sy];
          const n = composer(m, composer(miroir, composer(place, decale)));
          for (const f of b.entites) if (f.type !== "ATTDEF") poser(f, n, c, niveau + 1);
        }
        return;
      }
      default:
        ignorees.set(e.type, (ignorees.get(e.type) ?? 0) + 1);
    }
  };

  // Un ATTRIB suit son INSERT : c'est un texte comme un autre.
  for (const e of entites(sections.get("ENTITIES")!)) poser(e, [1, 0, 0, -1, 0, 0], null, 0);

  ignorees.delete("VIEWPORT");
  if (ignorees.size) scene.remarques.push(dire("Non montré : {liste}.", { liste: [...ignorees].map(([t, n]) => `${t} (${n})`).join(", ") }));
  if (coupe) scene.remarques.push(accord(maxTraits, "Dessin coupé à {n} trait.", "Dessin coupé à {n} traits."));
  if (!scene.traits.length && !scene.textes.length) throw new Error(dire("Ce DXF ne contient rien que Binome sache dessiner."));
  return scene;
}
