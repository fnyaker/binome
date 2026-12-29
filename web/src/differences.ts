// Les différences entre deux textes, ligne à ligne (docs/code.md § 3) : les
// blocs qu'on garde ou rejette, ce qui se montre, et la fusion à trois quand
// deux personnes ont changé le même fichier.

/** Les lignes [a0, a1) de l'avant deviennent les lignes [b0, b1) de l'après. */
export interface Bloc {
  a0: number;
  a1: number;
  b0: number;
  b1: number;
}

/** Les lignes d'un texte ; un texte fini par un retour en a une dernière, vide. */
export const lignes = (texte: string): string[] => texte.split("\n");

/** Au-delà de ce nombre de lignes changées, on ne cherche plus ce que les deux
 * textes ont en commun : le résultat serait illisible, et long à calculer. */
const TROP = 1000;

/** Ajoute des lignes à d'autres, une à une : `push(...l)` déborde sur un très long fichier. */
const verser = (out: string[], l: string[]) => {
  for (const x of l) out.push(x);
};

/** Ce qui change de `a` à `b`, au plus court (Myers), dans l'ordre. */
export function blocs(a: string[], b: string[]): Bloc[] {
  let debut = 0;
  while (debut < a.length && debut < b.length && a[debut] === b[debut]) debut++;
  let [fa, fb] = [a.length, b.length];
  while (fa > debut && fb > debut && a[fa - 1] === b[fb - 1]) {
    fa--;
    fb--;
  }
  const [n, m] = [fa - debut, fb - debut];
  if (n === 0 && m === 0) return [];
  const pas = n && m ? chemin(a, b, debut, n, m) : null;
  if (!pas) return [{ a0: debut, a1: fa, b0: debut, b1: fb }];
  // Les pas qui se suivent font un bloc.
  const out: Bloc[] = [];
  for (const { x, y, ajout } of pas) {
    const [i, j] = [x + debut, y + debut];
    const dernier = out.at(-1);
    if (dernier?.a1 === i && dernier.b1 === j) {
      if (ajout) dernier.b1++;
      else dernier.a1++;
    } else out.push({ a0: i, a1: ajout ? i : i + 1, b0: j, b1: ajout ? j + 1 : j });
  }
  return out;
}

interface Pas {
  x: number;
  y: number;
  /** Une ligne ajoutée ; sinon, retirée. */
  ajout: boolean;
}

/** Le plus court chemin de `a` à `b` ; `null` s'il est trop long. */
function chemin(a: string[], b: string[], debut: number, n: number, m: number): Pas[] | null {
  // Pour chaque diagonale k = x - y, le plus loin où l'on arrive en d pas.
  const loin = new Map<number, number>([[1, 0]]);
  const traces: Map<number, number>[] = [];
  const monte = (v: Map<number, number>, k: number, d: number) =>
    k === -d || (k !== d && v.get(k - 1)! < v.get(k + 1)!);
  for (let d = 0; d <= Math.min(n + m, TROP); d++) {
    traces.push(new Map(loin));
    for (let k = -d; k <= d; k += 2) {
      let x = monte(loin, k, d) ? loin.get(k + 1)! : loin.get(k - 1)! + 1;
      let y = x - k;
      while (x < n && y < m && a[debut + x] === b[debut + y]) {
        x++;
        y++;
      }
      loin.set(k, x);
      if (x >= n && y >= m) return remonter(traces, monte, n, m);
    }
  }
  return null;
}

function remonter(
  traces: Map<number, number>[],
  monte: (v: Map<number, number>, k: number, d: number) => boolean,
  x: number,
  y: number,
): Pas[] {
  const pas: Pas[] = [];
  for (let d = traces.length - 1; d > 0; d--) {
    const v = traces[d];
    const ajout = monte(v, x - y, d);
    const k = ajout ? x - y + 1 : x - y - 1;
    x = v.get(k)!;
    y = x - k;
    pas.push({ x, y, ajout });
  }
  return pas.reverse();
}

export function compterLignes(l: Bloc[]): { plus: number; moins: number } {
  return {
    plus: l.reduce((s, b) => s + b.b1 - b.b0, 0),
    moins: l.reduce((s, b) => s + b.a1 - b.a0, 0),
  };
}

/** Le texte `avant` où seuls ces blocs ont pris leur après. */
export function appliquerBlocs(avant: string, apres: string, l: Bloc[]): string {
  const [a, b] = [lignes(avant), lignes(apres)];
  const out: string[] = [];
  let ici = 0;
  for (const x of l) {
    verser(out, a.slice(ici, x.a0));
    verser(out, b.slice(x.b0, x.b1));
    ici = x.a1;
  }
  verser(out, a.slice(ici));
  return out.join("\n");
}

/** Le texte `apres` où les blocs rejetés ont repris leur avant. */
export const rejeter = (avant: string, apres: string, l: Bloc[], rejetes: number[]): string =>
  appliquerBlocs(
    avant,
    apres,
    l.filter((_, i) => !rejetes.includes(i)),
  );

/** Une ligne à l'écran : du texte et ses numéros, le titre d'un bloc, ou des
 * lignes inchangées repliées (`de` à `a`, dans l'après). */
export type Rangee =
  | { t: "egal"; texte: string; a: number; b: number }
  | { t: "moins"; texte: string; a: number; b: null; bloc: number }
  | { t: "plus"; texte: string; a: null; b: number; bloc: number }
  | { t: "bloc"; bloc: number }
  | { t: "pli"; de: number; a: number };

/** Ce qui se montre d'une différence : chaque bloc et `contexte` lignes autour.
 * `deplies` : les débuts des plis que l'humain a ouverts. */
export function rangees(
  avant: string[],
  apres: string[],
  l: Bloc[],
  contexte: number,
  deplies: ReadonlySet<number>,
): Rangee[] {
  const out: Rangee[] = [];
  // Après la dernière fin de ligne, il n'y a rien à lire.
  const fin = apres.length - (apres.at(-1) === "" ? 1 : 0);
  const egales = (b0: number, b1: number, decalage: number) => {
    for (let j = b0; j < Math.min(b1, fin); j++)
      out.push({ t: "egal", texte: apres[j], a: j + decalage + 1, b: j + 1 });
  };
  for (let i = 0; i <= l.length; i++) {
    const [b0, b1] = [l[i - 1]?.b1 ?? 0, l[i]?.b0 ?? fin];
    const decalage = i > 0 ? l[i - 1].a1 - l[i - 1].b1 : 0;
    const de = i > 0 ? Math.min(b1, b0 + contexte) : 0;
    const a = i < l.length ? Math.max(de, b1 - contexte) : b1;
    // Un pli d'une ligne prendrait autant de place qu'elle.
    if (a - de < 2 || deplies.has(de)) egales(b0, b1, decalage);
    else {
      egales(b0, de, decalage);
      out.push({ t: "pli", de, a });
      egales(a, b1, decalage);
    }
    const x = l[i];
    if (!x) break;
    out.push({ t: "bloc", bloc: i });
    for (let j = x.a0; j < x.a1; j++) out.push({ t: "moins", texte: avant[j], a: j + 1, b: null, bloc: i });
    for (let j = x.b0; j < x.b1; j++) out.push({ t: "plus", texte: apres[j], a: null, b: j + 1, bloc: i });
  }
  return out;
}

const MOT = /[\p{L}\p{N}_]/u;

/** La part qui change entre une ligne et celle qui la remplace, en mots
 * entiers ; `null` si elles n'ont rien à voir. */
export function mots(avant: string, apres: string): { avant: [number, number]; apres: [number, number] } | null {
  const court = Math.min(avant.length, apres.length);
  let debut = 0;
  while (debut < court && avant[debut] === apres[debut]) debut++;
  let fin = 0;
  while (fin < court - debut && avant[avant.length - 1 - fin] === apres[apres.length - 1 - fin]) fin++;
  // Reculer au début du mot, avancer à sa fin.
  const coupe = (s: string, i: number) => MOT.test(s[i - 1] ?? "") && MOT.test(s[i] ?? "");
  while (debut > 0 && (coupe(avant, debut) || coupe(apres, debut))) debut--;
  while (fin > 0 && (coupe(avant, avant.length - fin) || coupe(apres, apres.length - fin))) fin--;
  const commun = avant.slice(0, debut).trim().length + avant.slice(avant.length - fin).trim().length;
  if (avant === apres || commun === 0) return null;
  return { avant: [debut, avant.length - fin], apres: [debut, apres.length - fin] };
}

/** Un remplacement dans un texte, comme l'attend CodeMirror. */
export interface Changement {
  from: number;
  to: number;
  insert: string;
}

/** De quoi passer d'un texte à l'autre sans toucher au reste : le curseur et le
 * défilement d'un éditeur restent où ils sont. Positions dans `avant`. */
export function changements(avant: string, apres: string): Changement[] {
  const [a, b] = [lignes(avant), lignes(apres)];
  const debuts = [0];
  for (const l of a) debuts.push(debuts.at(-1)! + l.length + 1);
  return blocs(a, b).map((x) => {
    const insert = b.slice(x.b0, x.b1).join("\n");
    const vide = x.b0 === x.b1;
    if (x.a1 < a.length) return { from: debuts[x.a0], to: debuts[x.a1], insert: vide ? "" : `${insert}\n` };
    // Jusqu'à la fin : c'est le retour d'avant qui part ou qui vient.
    const premier = x.a0 === 0;
    return {
      from: premier ? 0 : debuts[x.a0] - 1,
      to: avant.length,
      insert: vide || premier ? insert : `\n${insert}`,
    };
  });
}

/** Un morceau d'une fusion : ce qui va de soi, ou deux versions à départager. */
export type MorceauFusion =
  | { t: "commun"; lignes: string[] }
  | { t: "conflit"; rang: number; base: string[]; mien: string[]; disque: string[] };

export interface Fusion {
  morceaux: MorceauFusion[];
  conflits: number;
}

/** Ce que l'humain garde d'un conflit : sa version, celle du disque, ou les deux. */
export type Choix = "mien" | "disque" | "deux";

const pareilles = (a: string[], b: string[]) => a.length === b.length && a.every((l, i) => l === b[i]);

/** Réunit deux versions parties de la même `base`. */
export function fusionner(base: string, mien: string, disque: string): Fusion {
  const [o, m, d] = [lignes(base), lignes(mien), lignes(disque)];
  const [bm, bd] = [blocs(o, m), blocs(o, d)];
  const morceaux: MorceauFusion[] = [];
  const commun = (l: string[]) => {
    const dernier = morceaux.at(-1);
    if (dernier?.t === "commun") verser(dernier.lignes, l);
    else if (l.length > 0) morceaux.push({ t: "commun", lignes: l });
  };
  let [i, j, conflits, ici] = [0, 0, 0, 0];
  // Le décalage entre la base et chaque version, avant le bloc suivant.
  let [dm, dd] = [0, 0];
  while (i < bm.length || j < bd.length) {
    const debut = Math.min(bm[i]?.a0 ?? Infinity, bd[j]?.a0 ?? Infinity);
    let fin = debut;
    const [m0, d0] = [debut + dm, debut + dd];
    // Tout ce qui se touche se décide ensemble.
    for (;;) {
      if (i < bm.length && bm[i].a0 <= fin) {
        fin = Math.max(fin, bm[i].a1);
        dm = bm[i].b1 - bm[i].a1;
        i++;
      } else if (j < bd.length && bd[j].a0 <= fin) {
        fin = Math.max(fin, bd[j].a1);
        dd = bd[j].b1 - bd[j].a1;
        j++;
      } else break;
    }
    commun(o.slice(ici, debut));
    ici = fin;
    const avant = o.slice(debut, fin);
    const [x, y] = [m.slice(m0, fin + dm), d.slice(d0, fin + dd)];
    if (pareilles(x, y) || pareilles(y, avant)) commun(x);
    else if (pareilles(x, avant)) commun(y);
    else morceaux.push({ t: "conflit", rang: conflits++, base: avant, mien: x, disque: y });
  }
  commun(o.slice(ici));
  return { morceaux, conflits };
}

/** De quoi reconnaître chaque passage à choisir après une relecture : son
 * contenu, et son tour parmi ceux qui ont le même. */
export function clesConflits(f: Fusion): string[] {
  const vus = new Map<string, number>();
  return f.morceaux.flatMap((m) => {
    if (m.t !== "conflit") return [];
    const contenu = JSON.stringify([m.base, m.mien, m.disque]);
    const n = vus.get(contenu) ?? 0;
    vus.set(contenu, n + 1);
    return [`${n} ${contenu}`];
  });
}

/** Le texte une fois chaque conflit décidé ; `null` s'il en reste. */
export function resoudre(f: Fusion, choix: (Choix | undefined)[]): string | null {
  const out: string[] = [];
  for (const x of f.morceaux) {
    if (x.t === "commun") verser(out, x.lignes);
    else {
      const c = choix[x.rang];
      if (!c) return null;
      if (c !== "mien") verser(out, x.disque);
      if (c !== "disque") verser(out, x.mien);
    }
  }
  return out.join("\n");
}
