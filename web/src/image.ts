// La carte Image (docs/images.md) : les types du moteur, la pile des
// opérations lue dans l'état de la carte, et ce qui se calcule sans la page.

import { type Zone, zoneDe } from "./annotations";
import { nomDe } from "./code";
import { instantLu, titreFichier } from "./fichier";
import { deplacer } from "./modeles";
import { plier } from "./rubriques";
import type { NomIcone } from "./components/Icone";

export type { Zone };
export { deplacer };
export interface Taille {
  w: number;
  h: number;
}

// ---- La carte ---------------------------------------------------------------

type Objet = Record<string, unknown>;
const objet = (v: unknown): Objet => (typeof v === "object" && v !== null ? (v as Objet) : {});

export const estCarteImage = (el: { manifeste?: unknown }): boolean => objet(el.manifeste).image === true;

/** L'image d'avant celle-ci, à comparer ou à reprendre. */
export function cheminAvant(el: { etat?: unknown; parametres?: unknown }): string | null {
  const { avant } = objet(el.etat);
  if (typeof avant !== "string") return null;
  const c = avant.trim();
  return c && c !== objet(el.parametres).chemin ? c : null;
}

/** Comme la carte Fichier : le nom du fichier, sauf si l'humain en a donné un. */
export const titreImage = (titre: string, avant: string | null, apres: string): string | null =>
  titre.trim() === "Image" ? nomDe(apres) : titreFichier(titre, avant, apres);

export const estImage = (chemin: string) => /\.(png|jpe?g|webp|gif|bmp|tiff?)$/i.test(chemin);
/** Binome sait écrire ce format : l'image peut se remplacer. */
export const seRemplace = (chemin: string) => /\.(png|jpe?g|webp)$/i.test(chemin);
export const estJpeg = (chemin: string) => /\.jpe?g$/i.test(chemin);

/** Au-delà, l'ancienne version n'est pas gardée (docs/code.md § 2). */
export const VERSION_GARDEE = 5 * 1024 * 1024;

// ---- Les opérations (docs/images.md § 2) --------------------------------------

export type Operation = { masquee?: true } & (
  | { op: "recadrer"; zone: Zone }
  | { op: "tourner"; degres: number }
  | { op: "retourner"; sens: "horizontal" | "vertical" }
  | { op: "redimensionner"; largeur?: number; hauteur?: number }
  | { op: "lumiere"; exposition?: number; contraste?: number; ombres?: number; hautesLumieres?: number; zone?: Zone }
  | { op: "couleurs"; saturation?: number; temperature?: number; zone?: Zone }
  | { op: "nettete" | "flou"; force: number; zone?: Zone }
  | { op: "cacher"; zone: Zone; couleur?: string }
  | { op: "fondTransparent"; couleur?: string; tolerance?: number }
  | { op: "fondUni"; couleur: string }
);
export type NomOp = Operation["op"];

export const MAX_OPERATIONS = 50;
export const COTE_MAX = 10_000;
export const TOLERANCE = 15;
/** Ce que vaut une couleur absente, et la première proposée : des données du
 * fichier, pas du thème. */
export const NOIR = `#${"0".repeat(6)}`;
export const BLANC = `#${"f".repeat(6)}`;

export const OPERATIONS: { op: NomOp; nom: string; icone: NomIcone; aide: string }[] = [
  { op: "recadrer", nom: "Recadrer", icone: "cadre", aide: "Ne garder qu'une partie de l'image." },
  { op: "tourner", nom: "Tourner", icone: "recharger", aide: "Un quart de tour, ou quelques degrés pour redresser." },
  { op: "retourner", nom: "Retourner", icone: "colonnes", aide: "Comme dans un miroir." },
  { op: "redimensionner", nom: "Redimensionner", icone: "agrandir", aide: "Changer la taille en pixels." },
  { op: "lumiere", nom: "Lumière", icone: "idee", aide: "Exposition, contraste, ombres et hautes lumières." },
  { op: "couleurs", nom: "Couleurs", icone: "palette", aide: "Saturation, température, noir et blanc." },
  { op: "nettete", nom: "Netteté", icone: "plan", aide: "Rendre les détails plus nets." },
  { op: "flou", nom: "Flou", icone: "oeil", aide: "Adoucir l'image, ou une zone. Pour un secret, préfère « Cacher »." },
  { op: "cacher", nom: "Cacher", icone: "rectangle", aide: "Un rectangle plein : rien ne se retrouve dessous." },
  { op: "fondTransparent", nom: "Fond transparent", icone: "gomme", aide: "Efface un fond uni qui touche les bords." },
  { op: "fondUni", nom: "Fond uni", icone: "image", aide: "Remplit ce qui est transparent." },
];
export const nomDeOp = (op: NomOp): string => OPERATIONS.find((o) => o.op === op)?.nom ?? "Retouche";

export interface Curseur {
  champ: string;
  nom: string;
  min: number;
  max: number;
}
const reglage = (champ: string, nom: string): Curseur => ({ champ, nom, min: -100, max: 100 });
const FORCE: Curseur[] = [{ champ: "force", nom: "Force", min: 0, max: 100 }];
/** Les curseurs d'une opération, dans l'ordre où ils se montrent. */
export const CURSEURS: Partial<Record<NomOp, Curseur[]>> = {
  lumiere: [reglage("exposition", "Exposition"), reglage("contraste", "Contraste"), reglage("ombres", "Ombres"), reglage("hautesLumieres", "Hautes lumières")],
  couleurs: [reglage("saturation", "Saturation"), reglage("temperature", "Température")],
  nettete: FORCE,
  flou: FORCE,
};

const serrer = (n: number, min: number, max: number) => Math.min(max, Math.max(min, n));
const net = (n: number) => Math.round(n * 10_000) / 10_000;
const nombre = (v: unknown, min: number, max: number): number | undefined =>
  Number.isFinite(v) ? serrer(v as number, min, max) : undefined;
const couleurLue = (v: unknown) => (typeof v === "string" && /^#[\da-f]{6}$/i.test(v) ? v : undefined);

function lireZone(v: unknown): Zone | undefined {
  if (!Array.isArray(v) || v.length !== 4 || !v.every(Number.isFinite)) return undefined;
  const [x, y, w, h] = v as Zone;
  const [a, b] = [serrer(x, 0, 1), serrer(y, 0, 1)];
  const z: Zone = [a, b, net(Math.min(w, 1 - a)), net(Math.min(h, 1 - b))];
  return z[2] > 0 && z[3] > 0 ? z : undefined;
}

/** Sans les champs absents : l'état d'une carte ne garde pas `undefined`. */
const sansVide = <T extends object>(o: T): T => Object.fromEntries(Object.entries(o).filter(([, v]) => v !== undefined)) as T;

function lireOperation(v: unknown): Operation | null {
  const o = objet(v);
  const op = o.op as NomOp;
  const commun = { op, masquee: o.masquee === true ? true : undefined };
  const zone = lireZone(o.zone);
  const couleur = couleurLue(o.couleur);
  const poser = (plus: object) => sansVide({ ...commun, ...plus }) as Operation;
  switch (op) {
    case "recadrer":
      return zone ? poser({ zone }) : null;
    case "cacher":
      return zone ? poser({ zone, couleur }) : null;
    case "tourner":
      return poser({ degres: nombre(o.degres, -180, 180) ?? 0 });
    case "retourner":
      return o.sens === "horizontal" || o.sens === "vertical" ? poser({ sens: o.sens }) : null;
    case "redimensionner": {
      const cote = (n: unknown) => (typeof n === "number" ? nombre(Math.round(n), 1, COTE_MAX) : undefined);
      const [largeur, hauteur] = [cote(o.largeur), cote(o.hauteur)];
      return largeur || hauteur ? poser({ largeur, hauteur }) : null;
    }
    case "lumiere":
    case "couleurs":
      return poser({ ...Object.fromEntries(CURSEURS[op]!.map((c) => [c.champ, nombre(o[c.champ], c.min, c.max)])), zone });
    case "nettete":
    case "flou":
      return poser({ force: nombre(o.force, 0, 100) ?? 0, zone });
    case "fondTransparent":
      return poser({ couleur, tolerance: nombre(o.tolerance, 0, 100) });
    case "fondUni":
      return couleur ? poser({ couleur }) : null;
    // Stryker disable next-line ConditionalExpression: sans lui, `undefined`, passé tout comme `null`.
    default:
      return null;
  }
}

/** La pile en cours. L'état d'une carte s'écrit de partout : ce qui ne se
 * comprend pas est passé. */
export function lirePile(el: { etat?: unknown }): Operation[] {
  const { operations } = objet(el.etat);
  if (!Array.isArray(operations)) return [];
  return operations.flatMap((v) => lireOperation(v) ?? []).slice(0, MAX_OPERATIONS);
}

/** `null` : la pile est pleine. */
export const ajouter = (pile: Operation[], o: Operation): Operation[] | null => (pile.length < MAX_OPERATIONS ? [...pile, o] : null);
/** Change des champs d'une opération ; `undefined` en retire un. */
export const regler = (pile: Operation[], i: number, plus: object): Operation[] =>
  pile.map((o, j) => (j === i ? sansVide({ ...o, ...plus }) : o));
export const masquer = (pile: Operation[], i: number): Operation[] => regler(pile, i, { masquee: pile[i].masquee ? undefined : true });
export const retirer = (pile: Operation[], i: number): Operation[] => pile.filter((_, j) => j !== i);

/** Réglée ainsi, elle laisse l'image telle quelle. */
export function sansEffet(o: Operation): boolean {
  if (o.op === "tourner") return o.degres === 0;
  if (o.op === "recadrer") return o.zone[2] === 1 && o.zone[3] === 1;
  const curseurs = CURSEURS[o.op];
  return !!curseurs && curseurs.every((c) => !(o as unknown as Objet)[c.champ]);
}

/** Ce que le moteur calcule : ni les masquées, ni celles qui ne font rien. */
export const aEnvoyer = (pile: Operation[]): Operation[] => pile.filter((o) => !o.masquee && !sansEffet(o));

/** Une opération qu'on vient d'ajouter ; `taille` : celle de l'image. */
export function opNeuve(op: NomOp, taille?: Taille): Operation {
  switch (op) {
    case "recadrer":
      return { op, zone: [0.1, 0.1, 0.8, 0.8] };
    case "cacher":
      return { op, zone: [0.35, 0.35, 0.3, 0.3] };
    case "tourner":
      return { op, degres: 90 };
    case "retourner":
      return { op, sens: "horizontal" };
    case "redimensionner":
      return { op, largeur: Math.min(COTE_MAX, taille?.w ?? 1600) };
    case "nettete":
      return { op, force: 30 };
    case "flou":
      return { op, force: 10 };
    case "fondUni":
      return { op, couleur: BLANC };
    default:
      return { op };
  }
}

/** Un angle tourné de `pas`, de −180 (exclu) à 180. */
export const tournerDe = (degres: number, pas: number): number => 180 - ((((180 - degres - pas) % 360) + 360) % 360);

/** Un nom à côté de celui-ci, dans un format que Binome écrit. */
export const nomVoisin = (chemin: string): string =>
  chemin.replace(/\.([^./]+)$/, (_, ext: string) => `-2.${seRemplace(chemin) ? ext : "png"}`);

/** Pourquoi ce nom de fichier ne va pas ; `null` : il va. */
export function fauteNom(nom: string): string | null {
  if (!nom.trim()) return "Donne un nom au fichier.";
  return seRemplace(nom.trim()) ? null : "Termine le nom par .png, .jpg ou .webp : ce sont les formats que Binome écrit.";
}

// Stryker disable next-line EqualityOperator: un réglage à 0 ne se dit pas.
const signe = (n: number) => `${n < 0 ? "−" : "+"}${Math.abs(n)}`;
const part = (n: number) => `${Math.round(n * 100)} %`;

/** Les réglages d'une opération, en quelques mots. */
export function resumer(o: Operation): string {
  switch (o.op) {
    case "recadrer":
    case "cacher":
      return `${part(o.zone[2])} × ${part(o.zone[3])}`;
    case "tourner":
      return `${String(o.degres).replace("-", "−").replace(".", ",")}°`;
    case "retourner":
      return o.sens === "horizontal" ? "gauche et droite" : "haut et bas";
    case "redimensionner":
      if (o.largeur && o.hauteur) return `${o.largeur} × ${o.hauteur} px`;
      return o.largeur ? `${o.largeur} px de large` : `${o.hauteur} px de haut`;
    case "fondTransparent":
      return o.couleur ?? "couleur des bords";
    case "fondUni":
      return o.couleur;
  }
  if (sansEffet(o)) return "sans effet";
  const mots = CURSEURS[o.op]!.flatMap(({ champ, nom, min }) => {
    const n = (o as unknown as Objet)[champ] as number | undefined;
    if (!n) return [];
    if (champ === "saturation" && n === -100) return ["noir et blanc"];
    return [`${nom.toLowerCase()} ${min < 0 ? signe(n) : n}`];
  });
  return [...mots, ...(o.zone ? ["dans une zone"] : [])].join(", ");
}

// ---- Une zone -----------------------------------------------------------------

export interface Point {
  x: number;
  y: number;
}
/** Le plus petit côté d'une zone. */
const ZONE_MIN = 0.01;

/** Des proportions en pixels, en parts de l'image : une zone va de 0 à 1. */
export const enParts = (rapport: number, t: Taille) => (rapport * t.h) / t.w;

/** La zone tirée d'un point à l'autre ; `rapport` : largeur sur hauteur, en parts. */
export function tracer(a: Point, b: Point, rapport: number | null = null): Zone | null {
  if (rapport === null) return zoneDe(a, b);
  const [gauche, haut] = [b.x < a.x, b.y < a.y];
  // Aussi grande que le geste, sans sortir de l'image.
  const place = { x: gauche ? a.x : 1 - a.x, y: haut ? a.y : 1 - a.y };
  const w = Math.min(Math.max(Math.abs(b.x - a.x), Math.abs(b.y - a.y) * rapport), place.x, place.y * rapport);
  const h = w / rapport;
  return zoneDe(a, { x: gauche ? a.x - w : a.x + w, y: haut ? a.y - h : a.y + h });
}

export const glisser = ([x, y, w, h]: Zone, dx: number, dy: number): Zone => [net(serrer(x + dx, 0, 1 - w)), net(serrer(y + dy, 0, 1 - h)), w, h];

/** Les coins, de gauche à droite puis de haut en bas : celui qui ne bouge pas
 * quand on tire le `coin`. */
export const coinOppose = ([x, y, w, h]: Zone, coin: number): Point => ({ x: coin % 2 ? x : x + w, y: coin > 1 ? y : y + h });

/** La plus grande zone de ces proportions qui tienne dans celle-ci, au milieu. */
export function auxProportions([x, y, w, h]: Zone, rapport: number): Zone {
  const l = Math.min(w, h * rapport);
  const a = l / rapport;
  return [net(x + (w - l) / 2), net(y + (h - a) / 2), net(l), net(a)];
}

export const PROPORTIONS: { id: string; libelle: string }[] = [
  { id: "libre", libelle: "Libres" },
  { id: "origine", libelle: "Celles de l'image" },
  { id: "1:1", libelle: "Carré (1:1)" },
  { id: "4:3", libelle: "Paysage 4:3" },
  { id: "3:2", libelle: "Paysage 3:2" },
  { id: "16:9", libelle: "Paysage 16:9" },
  { id: "3:4", libelle: "Portrait 3:4" },
  { id: "2:3", libelle: "Portrait 2:3" },
  { id: "9:16", libelle: "Portrait 9:16" },
];
/** Le rapport d'une zone à ces proportions ; `null` : libre. */
export function rapportDe(id: string, t: Taille): number | null {
  if (id === "origine") return 1;
  const [l, h] = id.split(":").map(Number);
  return h ? enParts(l / h, t) : null;
}

export const CHAMPS_ZONE = [{ nom: "Gauche" }, { nom: "Haut" }, { nom: "Largeur" }, { nom: "Hauteur" }] as const;
export const enPourCent = (n: number) => Math.round(n * 1000) / 10;

/** Pose un bord ou un côté de la zone, en pour cent ; elle reste dans l'image. */
export function poserChamp(z: Zone, champ: number, pourCent: number): Zone {
  const n = pourCent / 100;
  const out: Zone = [...z];
  const axe = champ % 2;
  if (champ < 2) {
    out[axe] = net(serrer(n, 0, 1 - ZONE_MIN));
    out[axe + 2] = net(Math.min(z[axe + 2], 1 - out[axe]));
  } else out[champ] = net(serrer(n, ZONE_MIN, 1 - z[axe]));
  return out;
}

// ---- Les modèles d'images -------------------------------------------------------

/** Un modèle, tel qu'il se règle. */
export interface ModeleImage {
  id: string;
  nom: string;
  sorte: "openai" | "gemini";
  adresse: string;
  modele: string;
}
/** Un modèle, tel qu'il se choisit ; `cle` : une clé est gardée. */
export interface ModelePret {
  id: string;
  nom: string;
  modele: string;
  local: boolean;
  cle: boolean;
}

export const DEPARTS: { nom: string; sorte: ModeleImage["sorte"]; adresse: string; cle: boolean; aide: string }[] = [
  { nom: "OpenAI", sorte: "openai", adresse: "https://api.openai.com/v1", cle: true, aide: "Un service payant : il faut une clé d'API." },
  { nom: "Google Gemini", sorte: "gemini", adresse: "https://generativelanguage.googleapis.com/v1beta", cle: true, aide: "Un service en ligne : il faut une clé d'API." },
  {
    nom: "Sur ce PC",
    sorte: "openai",
    adresse: "http://127.0.0.1:1234/v1",
    cle: false,
    aide: "Un serveur que tu lances toi-même (stable-diffusion.cpp, LocalAI…) : rien ne sort du PC.",
  },
];

/** Un id tiré du nom, que n'a aucun autre modèle. */
export function idModele(nom: string, liste: { id: string }[]): string {
  const base = plier(nom).split(/[^a-z\d]/).filter(Boolean).join("-").slice(0, 40) || "modele";
  let id = base;
  for (let n = 2; liste.some((m) => m.id === id); n++) id = `${base}-${n}`;
  return id;
}

/** Les modèles d'un serveur, ceux dont le nom parle d'images d'abord. */
export function rangerModeles(noms: string[]): string[] {
  const deImage = (n: string) => (/image/i.test(n) ? 0 : 1);
  return [...new Set(noms)].sort((a, b) => deImage(a) - deImage(b) || a.localeCompare(b));
}

/** Ce qui manque à la saisie ; `essai` : le modèle peut attendre. */
export function fauteModele(m: ModeleImage, essai = false): string | null {
  if (!m.nom.trim()) return "Donne un nom à ce modèle.";
  if (!/^https?:\/\/[^/\s]/.test(m.adresse)) return "L'adresse commence par https:// (ou http:// sur ce PC et le réseau local).";
  return essai || m.modele.trim() ? null : "Choisis un modèle : « Essayer » demande au serveur ceux qu'il a.";
}

export const modeleChoisi = (liste: ModelePret[], id: string | null): ModelePret | null => liste.find((m) => m.id === id) ?? liste[0] ?? null;

/** Ce que reçoit le modèle, et où : à lire avant d'appuyer. */
export function ceQuiPart(m: ModelePret, quoi: "description" | "image" | "zone"): string {
  if (m.local) return "Tout reste sur ce PC.";
  if (quoi === "description") return `Ta description part vers «\u00a0${m.nom}\u00a0», qui peut la facturer.`;
  const image = quoi === "zone" ? "un carré autour de la zone (toute l'image si la zone est trop grande)" : "toute l'image";
  return `Ta consigne et ${image} partent vers «\u00a0${m.nom}\u00a0», qui peut les facturer.`;
}

export type Format = "carre" | "paysage" | "portrait";
export const FORMATS: { id: Format; libelle: string }[] = [
  { id: "carre", libelle: "Carré" },
  { id: "paysage", libelle: "Paysage" },
  { id: "portrait", libelle: "Portrait" },
];

// ---- Les travaux ------------------------------------------------------------------

export interface Travail {
  id: string;
  carte: string | null;
  quoi: "creer" | "modifier" | "script";
  texte: string;
  /** Ce qui se passe : « Le modèle dessine… » */
  etape: string;
  depuis: string;
  etat: "encours" | "fini" | "erreur";
  /** Le fichier écrit. */
  chemin: string | null;
  raison: string | null;
}
export interface MessageTravail {
  type: "imageTravail";
  travail: Travail;
}

/** Un travail rapide se termine avant que la réponse « en cours » n'arrive : la fin l'emporte. */
const plusLoin = (connu: Travail, recu: Travail): Travail => (connu.etat === "encours" ? recu : connu);

/** La liste, le plus récent d'abord, avec cette étape. */
export const recevoirTravail = (liste: Travail[], t: Travail): Travail[] =>
  liste.some((x) => x.id === t.id) ? liste.map((x) => (x.id === t.id ? plusLoin(x, t) : x)) : [t, ...liste];

/** La liste relue au moteur, sans revenir en arrière. */
export const relireTravaux = (liste: Travail[], relue: Travail[]): Travail[] =>
  relue.map((t) => plusLoin(liste.find((x) => x.id === t.id) ?? t, t));

/** Ce que la carte doit dire : son travail en cours, ou son dernier échec. */
export function travailDe(liste: Travail[], carte: string): Travail | null {
  const miens = liste.filter((t) => t.carte === carte);
  const dernier = miens.find((t) => t.etat === "encours") ?? miens[0];
  return dernier && dernier.etat !== "fini" ? dernier : null;
}

const ECHECS = { creer: "L'image n'a pas été créée", modifier: "L'image n'a pas été modifiée", script: "Le script n'a pas abouti" } as const;
export const echecDe = (t: Travail): string => ECHECS[t.quoi];

/** Le temps passé, « 1:24 » ; vide si la date ne se lit pas. */
export function dureeDe(depuis: string, maintenant: number): string {
  const s = (maintenant - Date.parse(depuis)) / 1000;
  return Number.isNaN(s) ? "" : instantLu(Math.max(0, s));
}

// ---- Les demandes -------------------------------------------------------------------

/** Une demande à la fois : pendant qu'elle court, seule la dernière attend.
 * Un curseur qui bouge n'en empile donc pas cent. `faire` dit lui-même ses échecs. */
export function uneALaFois<T>(faire: (x: T) => Promise<void>): (x: T) => void {
  let occupe = false;
  let attente: { x: T } | null = null;
  const lancer = async (x: T) => {
    occupe = true;
    await faire(x).catch(() => {});
    occupe = false;
    const suite = attente;
    attente = null;
    if (suite) void lancer(suite.x);
  };
  return (x) => {
    if (occupe) attente = { x };
    else void lancer(x);
  };
}
