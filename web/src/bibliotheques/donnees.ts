// Des données lues pour être montrées (docs/cartes.md § 3) : un fichier CSV ou
// JSON, un texte collé ou un événement du bus deviennent une table aux colonnes
// typées. Servie aux cartes comme bibliothèque `donnees` (global `Donnees`) ;
// le modèle Graphique s'en sert.

import { region, traducteur } from "../langues/petit";
import en from "./donnees.en.json";

const { texte } = traducteur({ en });

export type Sorte = "nombre" | "date" | "texte";
export interface Colonne {
  nom: string;
  sorte: Sorte;
}
/** Une date est en millisecondes depuis 1970 ; une cellule vide vaut `null`. */
export type Cellule = number | string | null;
export interface Table {
  colonnes: Colonne[];
  lignes: Cellule[][];
}
/** Un point d'un flux : le moment, et une valeur par série. */
export interface Point {
  t: number;
  valeurs: Record<string, number | null>;
}

const SEPARATEURS = [",", ";", "\t"];

/** Un CSV en lignes de textes : guillemets, sauts de ligne dans une cellule,
 * virgule, point-virgule ou tabulation (le plus fréquent de la première ligne). */
export function lireCsv(brut: string): { lignes: string[][]; separateur: string } {
  const contenu = brut.replace(/^\ufeff/, "");
  const premiere = contenu.split("\n", 1)[0];
  const compte = (s: string) => premiere.split(s).length;
  const separateur = SEPARATEURS.reduce((a, b) => (compte(b) > compte(a) ? b : a));
  const lignes: string[][] = [];
  let ligne: string[] = [];
  let cellule = "";
  let dedans = false;
  const terminer = () => {
    ligne.push(cellule);
    cellule = "";
    if (ligne.some((c) => c !== "")) lignes.push(ligne);
    ligne = [];
  };
  for (let i = 0; i < contenu.length; i++) {
    const c = contenu[i];
    if (dedans) {
      if (c !== '"') cellule += c;
      else if (contenu[i + 1] === '"') cellule += contenu[++i];
      else dedans = false;
    } else if (c === '"' && cellule === "") dedans = true;
    else if (c === separateur) {
      ligne.push(cellule);
      cellule = "";
    } else if (c === "\n") terminer();
    else if (c !== "\r") cellule += c;
  }
  terminer();
  return { lignes, separateur };
}

const NOMBRE = /^[-+]?(\d+([.,]\d*)?|[.,]\d+)(e[-+]?\d+)?$/i;

/** Un nombre écrit avec un point ou une virgule ; `null` sinon. */
export function nombre(v: unknown): number | null {
  if (typeof v === "number") return Number.isFinite(v) ? v : null;
  if (typeof v !== "string") return null;
  // Les milliers à la française : « 12 500 », avec une espace, fine ou non.
  const t = v.trim().replace(/(?<=\d)[ \u00a0\u202f](?=\d{3}(\D|$))/g, "");
  return NOMBRE.test(t) ? Number(t.replace(",", ".")) : null;
}

const ISO = /^\d{4}-\d{2}(-\d{2}([T ]\d{2}:\d{2}(:\d{2}(\.\d+)?)?(Z|[-+]\d{2}:?\d{2})?)?)?$/;
const FRANCAISE = /^(\d{1,2})\/(\d{1,2})\/(\d{4})(?: (\d{1,2}):(\d{2})(?::(\d{2}))?)?$/;

/** Une date ISO ou jour/mois/année, en millisecondes ; `null` sinon. */
export function date(v: unknown): number | null {
  if (typeof v !== "string") return null;
  const t = v.trim();
  const f = FRANCAISE.exec(t);
  if (f) {
    const [jour, mois, an, h = 0, m = 0, s = 0] = f.slice(1).map((x) => (x === undefined ? undefined : Number(x))) as number[];
    const d = new Date(an, mois - 1, jour, h, m, s);
    // Le 31 février n'est pas une date.
    return d.getDate() === jour && d.getMonth() === mois - 1 ? d.getTime() : null;
  }
  if (!ISO.test(t)) return null;
  // Un jour sans heure est celui du lecteur, pas celui de Greenwich.
  const ms = Date.parse(t.length === 10 ? `${t}T00:00` : t.length === 7 ? `${t}-01T00:00` : t);
  return Number.isNaN(ms) ? null : ms;
}

const vide = (v: unknown) => v === null || v === undefined || (typeof v === "string" && v.trim() === "");

/** Donne une sorte à chaque colonne : nombre ou date si toutes ses cellules
 * remplies en sont, texte sinon. */
export function typer(noms: string[], lignes: unknown[][]): Table {
  const sortes = noms.map((_, i): Sorte => {
    const pleines = lignes.map((l) => l[i]).filter((v) => !vide(v));
    if (pleines.length === 0) return "texte";
    if (pleines.every((v) => nombre(v) !== null)) return "nombre";
    return pleines.every((v) => date(v) !== null) ? "date" : "texte";
  });
  const lire = { nombre, date, texte: (v: unknown) => (typeof v === "object" ? JSON.stringify(v) : String(v)) };
  return {
    colonnes: noms.map((nom, i) => ({ nom, sorte: sortes[i] })),
    lignes: lignes.map((l) => sortes.map((s, i) => (vide(l[i]) ? null : lire[s](l[i])))),
  };
}

/** Des noms de colonnes sans vide ni doublon. */
function nommer(noms: unknown[]): string[] {
  const pris = new Set<string>();
  return noms.map((n, i) => {
    const base = vide(n) ? texte("Colonne {n}", { n: i + 1 }) : String(n).trim();
    let nom = base;
    for (let k = 2; pris.has(nom); k++) nom = `${base} (${k})`;
    pris.add(nom);
    return nom;
  });
}

/** Des lignes dont la première donne les noms, si elle n'a pas de nombre. */
function avecEntete(lignes: unknown[][]): Table {
  const largeur = Math.max(...lignes.map((l) => l.length));
  const [premiere] = lignes;
  const entete = premiere.every((c) => nombre(c) === null && date(c) === null);
  const noms = nommer(Array.from({ length: largeur }, (_, i) => (entete ? premiere[i] : null)));
  return typer(noms, entete ? lignes.slice(1) : lignes);
}

const estObjet = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** Des objets : une colonne par clé, dans l'ordre où elles paraissent. */
function deObjets(objets: Record<string, unknown>[], noms?: string[]): Table {
  const cles = noms ?? [...new Set(objets.flatMap((o) => Object.keys(o)))];
  return typer(cles, objets.map((o) => cles.map((c) => o[c])));
}

/** Une valeur JSON en table ; lève une erreur lisible. */
export function deJson(v: unknown): Table {
  const refus = new Error(
    texte("Ce JSON n'est pas une table (attendu : une liste d'objets, une liste de lignes, { colonnes, lignes }, ou un objet de listes ou de nombres)."),
  );
  if (Array.isArray(v) && v.length > 0) {
    if (v.every(estObjet)) return deObjets(v);
    if (v.every(Array.isArray)) return avecEntete(v as unknown[][]);
    if (v.every((x) => !estObjet(x) && !Array.isArray(x))) return typer([texte("Rang"), texte("Valeur")], v.map((x, i) => [i + 1, x]));
  }
  if (estObjet(v)) {
    if (Array.isArray(v.lignes)) {
      const noms = Array.isArray(v.colonnes) ? v.colonnes.map(String) : undefined;
      if (v.lignes.every(estObjet)) return deObjets(v.lignes, noms);
      if (v.lignes.every(Array.isArray)) return noms ? typer(noms, v.lignes as unknown[][]) : avecEntete(v.lignes as unknown[][]);
      if (v.lignes.some((l) => estObjet(l) || Array.isArray(l))) throw refus;
    }
    const cles = Object.keys(v);
    const listes = Object.values(v);
    if (cles.length > 0 && listes.every(Array.isArray)) {
      const hauteur = Math.max(...listes.map((l) => (l as unknown[]).length));
      return typer(cles, Array.from({ length: hauteur }, (_, i) => listes.map((l) => (l as unknown[])[i])));
    }
    if (cles.length > 0 && listes.every((x) => nombre(x) !== null)) return typer([texte("Nom"), texte("Valeur")], Object.entries(v));
  }
  throw refus;
}

/** Un texte CSV ou JSON en table ; lève une erreur lisible. */
export function deTexte(brut: string): Table {
  const t = brut.trim();
  if (t === "") throw new Error(texte("Il n'y a pas encore de données."));
  if (t.startsWith("{") || t.startsWith("[")) {
    let v: unknown;
    try {
      v = JSON.parse(t);
    } catch (e) {
      throw new Error(texte("Ce JSON ne se lit pas : {erreur}", { erreur: (e as Error).message }));
    }
    return deJson(v);
  }
  const table = avecEntete(lireCsv(t).lignes);
  if (table.lignes.length === 0) throw new Error(texte("Il n'y a que les noms des colonnes : aucune ligne de données."));
  return table;
}

/** Un événement du bus : un point d'un flux (types `mesures` et `valeur`) ou
 * une table entière (type `table`). */
export function deBus(donnees: unknown, horodatage: number): Point | Table {
  const d = Object(donnees) as Record<string, unknown>;
  if (estObjet(d.valeurs)) {
    const valeurs = Object.fromEntries(Object.entries(d.valeurs).map(([k, v]) => [k, nombre(v)]));
    return { t: typeof d.t === "number" ? d.t : horodatage, valeurs };
  }
  if ("valeur" in d) return { t: horodatage, valeurs: { [typeof d.nom === "string" && d.nom ? d.nom : texte("Valeur")]: nombre(d.valeur) } };
  // Les mêmes mesures sans « valeurs » : le moment et ses nombres, à plat.
  const { t, ...reste } = d;
  const nombres = Object.values(reste);
  if (typeof t === "number" && nombres.length > 0 && nombres.every((v) => typeof v === "number")) return { t, valeurs: reste as Record<string, number> };
  return deJson(donnees);
}

export const estPoint = (x: Point | Table): x is Point => "valeurs" in x;

/** La table d'un flux : le moment, puis une colonne par série. */
export const tableDeFlux = (): Table => ({ colonnes: [{ nom: texte("Temps"), sorte: "date" }], lignes: [] });

/** Ajoute un point à la table d'un flux et n'en garde que `max`. */
export function ajouterPoint(table: Table, point: Point, max: number): void {
  for (const nom of Object.keys(point.valeurs)) {
    if (table.colonnes.slice(1).some((c) => c.nom === nom)) continue;
    table.colonnes.push({ nom, sorte: "nombre" });
    for (const l of table.lignes) l.push(null);
  }
  table.lignes.push([point.t, ...table.colonnes.slice(1).map((c) => point.valeurs[c.nom] ?? null)]);
  table.lignes.splice(0, table.lignes.length - max);
}

/** Les colonnes à montrer : `abscisse` (−1 : le rang de la ligne) et les séries. */
export interface Choix {
  abscisse: number;
  series: number[];
}

/** Choisit les colonnes : celles qu'on nomme, sinon la première pour
 * l'abscisse et les nombres qui restent. Lève une erreur en français. */
export function choisir(table: Table, abscisse: string, series: string[]): Choix {
  const noms = table.colonnes.map((c) => c.nom);
  const trouver = (nom: string) => {
    const i = noms.findIndex((n) => n.toLowerCase() === nom.trim().toLowerCase());
    if (i < 0) throw new Error(texte("La colonne « {nom} » n'existe pas. Colonnes : {noms}.", { nom: nom.trim(), noms: noms.join(", ") }));
    return i;
  };
  const demandees = series.filter((s) => s.trim()).map(trouver);
  for (const i of demandees) {
    if (table.colonnes[i].sorte !== "nombre") throw new Error(texte("La colonne « {nom} » n'a pas que des nombres.", { nom: noms[i] }));
  }
  const nombres = table.colonnes.flatMap((c, i) => (c.sorte === "nombre" ? [i] : []));
  // Une seule colonne de nombres : c'est la série, contre le rang.
  const premiere = nombres.length === 1 && nombres[0] === 0 ? -1 : 0;
  const x = abscisse.trim() ? trouver(abscisse) : demandees.includes(premiere) ? -1 : premiere;
  const y = demandees.length > 0 ? demandees : nombres.filter((i) => i !== x);
  if (y.length === 0) throw new Error(texte("Aucune colonne de nombres à montrer. Colonnes : {noms}.", { noms: noms.join(", ") }));
  return { abscisse: x, series: y };
}

export type Forme = "courbe" | "barres" | "aires" | "nuage";

/** La forme qui convient quand personne n'a choisi : des barres pour des noms,
 * une courbe pour un temps ou un nombre. */
export const formeAuto = (table: Table, { abscisse }: Choix): Forme =>
  abscisse >= 0 && table.colonnes[abscisse].sorte === "texte" ? "barres" : "courbe";

const S = 1000;
const MIN = 60 * S;
const H = 60 * MIN;
const J = 24 * H;
/** De la seconde à la semaine, en secondes. */
const PAS = [1, 2, 5, 10, 30, 60, 120, 300, 600, 1800, 3600, 7200, 21_600, 43_200, 86_400, 172_800, 604_800].map((s) => s * S);

/** Des graduations rondes pour un axe de dates : `nombre` au plus. */
export function graduations(min: number, max: number, nombre: number): number[] {
  const pas = PAS.find((p) => (max - min) / p < nombre);
  const out: number[] = [];
  if (pas) {
    // Rondes à l'heure du lecteur, pas à celle de Greenwich.
    const decalage = new Date(min).getTimezoneOffset() * MIN;
    for (let t = Math.ceil((min - decalage) / pas) * pas + decalage; t <= max; t += pas) out.push(t);
    return out;
  }
  // Au-delà de la semaine : des débuts de mois, puis d'années.
  const mois = [1, 3, 6, 12, 24, 60, 120, 600].find((m) => (max - min) / (30 * J * m) < nombre) ?? 1200;
  const d = new Date(min);
  // Stryker disable next-line ArithmeticOperator: partir de plus loin donne les mêmes mois.
  const premier = Math.floor((d.getFullYear() * 12) / mois) * mois;
  for (let m = premier; ; m += mois) {
    const t = new Date(0, m - 1900 * 12, 1).getTime();
    if (t > max) return out;
    if (t >= min) out.push(t);
  }
}

/** Une date en peu de mots, selon l'étendue montrée ; minuit dit le jour. */
export function dateCourte(t: number, etendue: number): string {
  const d = new Date(t);
  const minuit = new Date(t).setHours(0, 0, 0, 0) === t;
  const o: Intl.DateTimeFormatOptions =
    etendue <= 10 * MIN
      ? { hour: "2-digit", minute: "2-digit", second: "2-digit" }
      : etendue <= J && !minuit
        ? { hour: "2-digit", minute: "2-digit" }
        : etendue <= 7 * J && !minuit
          ? { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" }
          : etendue <= 366 * J
            ? { day: "numeric", month: "short" }
            : { month: "short", year: "numeric" };
  return d.toLocaleString(region(), o);
}

/** Le signe qui sépare les décimales dans la région. */
const virgule = () => (1.5).toLocaleString(region()).charAt(1);

/** Un nombre à la façon de la région, six chiffres utiles au plus. */
export const ecrireNombre = (v: number): string =>
  Math.abs(v) >= 1e15 || (v !== 0 && Math.abs(v) < 1e-6)
    ? v.toExponential(3).replace(".", virgule())
    : v.toLocaleString(region(), Number.isInteger(v) ? {} : { maximumSignificantDigits: 6 });

/** Une cellule telle qu'on la lit dans une table ou une bulle. */
export function ecrire(v: Cellule, sorte: Sorte): string {
  if (v === null) return "";
  if (sorte === "date") return new Date(v).toLocaleString(region());
  return typeof v === "number" ? ecrireNombre(v) : v;
}
