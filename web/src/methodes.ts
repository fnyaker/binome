// La carte Méthodes vue de l'interface (docs/methodes.md) : les types du moteur
// (§ 7) et ce qui se calcule sans la page.

import { compter } from "./mots";
import { ilYA } from "./quand";
import { plier } from "./rubriques";

export type SourceMethode = "projet" | "commun" | "livree";
export type Rigueur = "rappeler" | "proposer";

export interface Methode {
  source: SourceMethode;
  nom: string;
  description: string;
  /** Ce qu'on dit en demandant cela, le plus parlant d'abord. */
  mots: string[];
  /** Les outils de Binome qui la déclenchent. */
  outils: string[];
  rigueur: Rigueur;
  /** Une source plus proche a le même nom. */
  remplacee: boolean;
  /** Pour ce projet, par nom. */
  coupee: boolean;
  /** Écrite ailleurs, pas encore acceptée. */
  aRelire: boolean;
  /** Pourquoi elle est illisible ; le reste est alors vide. */
  probleme: string | null;
  /** À côté de SKILL.md. */
  fichiers: string[];
  /** Celle du dossier entier. */
  empreinte: string;
  /** Environ. */
  jetons: number;
  servie: { fois: number; quand: string; agent: string } | null;
}

export interface VersionMethode {
  id: string;
  quand: string;
  auteur: string;
}

export interface MethodeEntiere extends Methode {
  /** Sans l'en-tête. */
  texte: string;
  /** SKILL.md tel quel : ce qu'on relit avant d'accepter. */
  brut: string;
  /** La plus récente d'abord. */
  versions: VersionMethode[];
}

export interface SaisieMethode {
  description: string;
  mots: string[];
  outils: string[];
  rigueur: Rigueur;
  texte: string;
  /** Celle qu'on a lue ; `null` : la méthode n'existe pas encore. */
  empreinte: string | null;
}

export interface OutilMethode {
  nom: string;
  libelle: string;
}

export interface EtatMethodes {
  /** Le réglage `methods` du projet. */
  actif: boolean;
  sens: "absent" | "installation" | "pret" | "eteint";
  /** De quoi choisir un déclencheur. */
  outils: OutilMethode[];
  methodes: Methode[];
  /** Celles qu'on peut encore remettre. */
  retirees: { source: SourceMethode; nom: string; version: VersionMethode }[];
}

export const SOURCES: { source: SourceMethode; titre: string; une: string }[] = [
  { source: "projet", titre: "De ce projet", une: "De ce projet" },
  { source: "commun", titre: "De tous les projets", une: "De tous les projets" },
  { source: "livree", titre: "Livrées avec Binome", une: "Livrée avec Binome" },
];

export function estMethodes(el: { manifeste?: unknown }): boolean {
  return (el.manifeste as { methodes?: unknown } | null | undefined)?.methodes === true;
}

/** La carte Méthodes du projet : celle du canevas affiché d'abord. */
export function carteMethodes(elements: Record<string, { canvas: string; manifeste?: unknown }>, canevas: string): string | null {
  const ids = Object.keys(elements).filter((id) => estMethodes(elements[id]));
  return ids.find((id) => elements[id].canvas === canevas) ?? ids[0] ?? null;
}

type Place = Pick<Methode, "source" | "nom">;

export const cleDe = (m: Place): string => `${m.source}/${m.nom}`;

export function parCle(cle: string): Place | null {
  const [debut, nom] = cle.split("/");
  const source = SOURCES.find((s) => s.source === debut)?.source;
  return source && nom ? { source, nom } : null;
}

/** Un fichier d'une méthode du projet, depuis le dossier de travail. */
export const cheminDe = (nom: string, fichier: string): string => `.agents/skills/${nom}/${fichier}`;

// ---- La liste ---------------------------------------------------------------

/** Elle attend d'être lue ; illisible, elle ne s'accepte pas. */
export const attendRelecture = (m: Methode): boolean => m.aRelire && !m.probleme;

/** Celles où se trouve chaque mot cherché : à relire d'abord, puis par source. */
export function groupes(methodes: Methode[], q: string): { titre: string; methodes: Methode[] }[] {
  const mots = plier(q).split(/\s/);
  const vues = methodes.filter((m) => {
    const texte = plier([m.nom, m.description, ...m.mots].join(" "));
    return mots.every((mot) => texte.includes(mot));
  });
  return [
    { titre: "À relire", methodes: vues.filter(attendRelecture) },
    ...SOURCES.map((s) => ({ titre: s.titre, methodes: vues.filter((m) => m.source === s.source && !attendRelecture(m)) })),
  ].filter((g) => g.methodes.length > 0);
}

/** Pourquoi les agents ne la reçoivent pas. */
export function marques(m: Methode): { texte: string; ton: "attention" | "danger" | "" }[] {
  if (m.probleme) return [{ texte: "Illisible", ton: "danger" }];
  return [
    ...(m.aRelire ? [{ texte: "À relire", ton: "attention" as const }] : []),
    ...(m.coupee ? [{ texte: "Coupée", ton: "" as const }] : []),
    ...(m.remplacee ? [{ texte: "Remplacée", ton: "" as const }] : []),
  ];
}

/** Ce qui a servi, et ce qu'elle coûte à lire. */
export function phraseUsage({ servie, jetons }: Methode, maintenant: number): string {
  const lue = servie
    ? `Lue ${servie.fois} fois, ${servie.fois > 1 ? "la dernière " : ""}par ${servie.agent} ${ilYA(servie.quand, maintenant)}`
    : "Pas encore lue";
  return jetons > 0 ? `${lue} · environ ${jetons.toLocaleString("fr-FR")} jeton${jetons > 1 ? "s" : ""}` : lue;
}

/** De qui et de quand est une version. */
export const phraseVersion = (v: VersionMethode, maintenant: number): string => `${v.auteur}, ${ilYA(v.quand, maintenant)}`;

/** Comment elles se retrouvent, en ce moment. */
export function phraseSens(sens: EtatMethodes["sens"]): string {
  if (sens === "installation") return "modèle de sens en cours d'installation";
  return sens === "pret" ? "retrouvées par mots et par sens" : "retrouvées par mots";
}

/** Celle que les agents reçoivent à la place de celle-ci. */
export function remplacante(m: Methode, methodes: Methode[]): Methode | undefined {
  return m.remplacee ? methodes.find((x) => x.nom === m.nom && !x.remplacee) : undefined;
}

/** Où elle peut se copier : là où son nom est libre, donc pas chez elle. */
export function copiesPossibles(m: Methode, methodes: Methode[]): ("projet" | "commun")[] {
  if (m.aRelire || m.probleme) return [];
  return (["projet", "commun"] as const).filter((vers) => !methodes.some((x) => x.source === vers && x.nom === m.nom));
}

// ---- Écrire -----------------------------------------------------------------

/** Les limites du moteur (docs/methodes.md § 1). */
export const NOM_MAX = 64;
const DESCRIPTION_MAX = 1024;
const TEXTE_MAX = 40_000;
const MOTS_MAX = 100;
const MOT_MAX = 60;
export const OUTILS_MAX = 10;

/** Ce qu'on écrit, pas encore enregistré. */
export interface BrouillonMethode extends Omit<SaisieMethode, "mots"> {
  source: SourceMethode;
  nom: string;
  /** Tels qu'on les tape. */
  mots: string;
}

export const brouillonNeuf = (): BrouillonMethode => ({
  source: "projet",
  nom: "",
  description: "",
  mots: "",
  outils: [],
  rigueur: "rappeler",
  texte: "",
  empreinte: null,
});

export const brouillonDe = (m: MethodeEntiere): BrouillonMethode => ({
  source: m.source,
  nom: m.nom,
  description: m.description,
  mots: m.mots.join(", "),
  outils: m.outils,
  rigueur: m.rigueur,
  texte: m.texte,
  empreinte: m.empreinte,
});

/** Les mots, séparés par des virgules ou des lignes, chacun une fois. */
export const motsDe = (texte: string): string[] => [...new Set(texte.split(/[,\n]/).map((m) => m.trim()))].filter(Boolean);

export const versSaisie = (b: BrouillonMethode): SaisieMethode => ({
  description: b.description.trim(),
  mots: motsDe(b.mots),
  outils: b.outils,
  rigueur: b.rigueur,
  texte: b.texte,
  empreinte: b.empreinte,
});

/** « Corriger un bug » devient `corriger-un-bug`, le nom de son dossier. */
export const nomDepuis = (texte: string): string =>
  plier(texte)
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-/, "")
    .slice(0, NOM_MAX)
    .replace(/-$/, "");

const longueur = (t: string) => [...t].length;

/** Pourquoi elle ne peut pas s'enregistrer ; `null` : elle le peut. `prises` :
 * celles dont une neuve ne peut pas prendre le nom. */
export function refusMethode(b: BrouillonMethode, prises: Methode[]): string | null {
  const s = versSaisie(b);
  if (!b.nom) return "Donne-lui un nom.";
  if (prises.some((m) => cleDe(m) === cleDe(b))) return `« ${b.nom} » existe déjà ici : choisis un autre nom, ou change celle-là.`;
  if (!s.description) return "Dis en une phrase à quoi elle sert : c'est ce que l'agent lit d'abord.";
  if (longueur(s.description) > DESCRIPTION_MAX) return `Description trop longue : ${compter(DESCRIPTION_MAX, "caractère")} au plus.`;
  if (s.mots.length > MOTS_MAX) return `Trop de mots : ${MOTS_MAX} au plus.`;
  const long = s.mots.find((m) => longueur(m) > MOT_MAX);
  if (long) return `« ${long} » est trop long : ${compter(MOT_MAX, "caractère")} au plus.`;
  if (s.outils.length > OUTILS_MAX) return `Trop d'outils : ${OUTILS_MAX} au plus.`;
  if (!s.texte.trim()) return "Écris comment s'y prendre.";
  return longueur(s.texte) > TEXTE_MAX ? `Texte trop long : ${compter(TEXTE_MAX, "caractère")} au plus.` : null;
}

const CHAMPS: [keyof SaisieMethode, string][] = [
  ["description", "la description"],
  ["mots", "les mots"],
  ["outils", "les outils"],
  ["rigueur", "la façon de la donner"],
  ["texte", "le texte"],
];

/** Ce qui diffère entre deux versions d'une méthode. */
export const champsDifferents = (a: SaisieMethode, b: SaisieMethode): string[] =>
  CHAMPS.filter(([cle]) => JSON.stringify(a[cle]) !== JSON.stringify(b[cle])).map(([, nom]) => nom);

/** « a, b et c ». */
export const enListe = (l: string[]): string => (l.length > 1 ? `${l.slice(0, -1).join(", ")} et ${l.at(-1)}` : l[0]);

// ---- Ce que garde le navigateur ---------------------------------------------

/** Le nom du brouillon d'une méthode, ou de la neuve (`champGarde`). */
export const cleBrouillon = (projet: string, cle: string): string => `methode.${projet}.${cle}`;

export function lireBrouillon(brut: string): BrouillonMethode | null {
  try {
    const b = JSON.parse(brut) as BrouillonMethode;
    return typeof b.texte === "string" ? b : null;
  } catch {
    return null;
  }
}

/** La méthode qu'on crée, dans `VueMethodes.ouverte`. */
export const NEUVE = "nouvelle";

export interface VueMethodes {
  q: string;
  /** La clé de la méthode ouverte, ou `NEUVE` ; `null` : la liste. */
  ouverte: string | null;
  edition: boolean;
}

const cleVue = (projet: string, carte: string) => `binome.methodes.${projet}.${carte}`;

export function vueMethodesGardee(projet: string, carte: string): VueMethodes {
  const depart: VueMethodes = { q: "", ouverte: null, edition: false };
  try {
    return { ...depart, ...JSON.parse(localStorage.getItem(cleVue(projet, carte))!) };
  } catch {
    return depart;
  }
}

export function garderVueMethodes(projet: string, carte: string, v: VueMethodes) {
  try {
    localStorage.setItem(cleVue(projet, carte), JSON.stringify(v));
  } catch {
    // Stockage plein ou refusé : la carte repart de la liste, rien de plus.
  }
}
