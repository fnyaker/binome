// La carte Fichier vue de l'interface (docs/fichier.md) : les types du moteur
// (§ 6) et ce qui se calcule sans la page.

import type { Evenement } from "./cartes/pont-carte";
import { type Auteur, type Changement, SUJET_FICHIER, type Version, dossierDe, estMoi, nomDe } from "./code";
import type { Plage } from "./liaisonCode";
import type { MessageBus } from "./sync";
import { region, tr } from "./langues/langue";

export type Vue =
  | "markdown"
  | "pdf"
  | "html"
  | "image"
  | "table"
  | "classeur"
  | "document"
  | "audio"
  | "video"
  | "mermaid"
  | "texte"
  | "modele"
  | "autre";

export interface Infos {
  chemin: string;
  existe: boolean;
  vue: Vue;
  /** « vue-3d »…, si `vue` vaut « modele ». */
  modele: string | null;
  taille: number;
  empreinte: string;
  type: string;
  ecriture: boolean;
  modifie: string;
}

export type Cote = "avant" | "apres";
/** Une version à lire au lieu du disque. */
export interface Source {
  version: number;
  cote: Cote;
}

export interface Classeur {
  feuilles: string[];
  feuille: string;
  lignes: string[][];
  tronque: boolean;
}

/** Où en est la conversion d'un document de bureau (docs/fichier.md § 5). */
export interface EtatDocument {
  etat: "pret" | "a-preparer" | "preparation" | "conversion" | "erreur";
  raison: string | null;
}
export interface MessageDocument extends EtatDocument {
  type: "document";
  chemin: string;
}

/** Un agent, ou l'humain ailleurs, montre un fichier (docs/fichier.md § 4). */
export interface MontrerFichier {
  type: "montrerFichier";
  carte: string;
  chemin: string;
  page?: number;
  ligne?: number;
  instant?: number;
}

/** Où aller dans un fichier. */
export interface Endroit {
  page?: number;
  lignes?: Plage;
  instant?: number;
}

// ---- La carte ---------------------------------------------------------------

export function estFichier(el: { manifeste?: unknown }): boolean {
  return (el.manifeste as { fichier?: unknown } | null | undefined)?.fichier === true;
}

/** `./a` et `a` sont le même fichier. */
export const propre = (chemin: string) => chemin.trim().replace(/^(\.\/|\/projet\/)+/, "");

/** Le fichier que montre cette carte ; `null` : pas encore choisi. */
export function cheminFichier(el: { parametres?: unknown }): string | null {
  const c = (el.parametres as { chemin?: unknown } | null | undefined)?.chemin;
  return typeof c === "string" ? propre(c) || null : null;
}

type Elements = Record<string, { canvas: string; manifeste?: unknown; parametres?: unknown }>;

/** La carte qui montre déjà ce fichier : celle du canevas affiché d'abord. */
export function carteFichier(elements: Elements, canevas: string, chemin: string): string | null {
  const ids = Object.keys(elements).filter((id) => estFichier(elements[id]) && cheminFichier(elements[id]) === chemin);
  return ids.find((id) => elements[id].canvas === canevas) ?? ids[0] ?? null;
}

/** Le titre que prend la carte quand son fichier change ; `null` : elle garde
 * celui que l'humain lui a donné. */
export function titreFichier(titre: string, avant: string | null, apres: string): string | null {
  const t = titre.trim();
  const nom = nomDe(apres);
  // Le titre d'origine, dans la langue d'alors.
  // pas-un-texte : le titre d'une carte posée en français
  const libre = t === "" || t === "Fichier" || t === tr("Fichier") || (avant !== null && t === nomDe(avant));
  return libre && t !== nom ? nom : null;
}

// ---- Comment montrer --------------------------------------------------------

export type Mode = "rendu" | "deux" | "source";
const RENDU = { id: "rendu", libelle: tr("Lecture"), titre: tr("Le document mis en forme") } as const;
const DEUX = { id: "deux", libelle: tr("Les deux"), titre: tr("La source et le résultat, côte à côte") } as const;
const SOURCE = { id: "source", libelle: tr("Source"), titre: tr("Le texte, pour le modifier") } as const;

/** Les façons de montrer un texte qui se dessine ; vide : il n'y en a qu'une. */
export function modesDe(vue: Vue): { id: Mode; libelle: string; titre: string }[] {
  if (vue === "markdown" || vue === "mermaid") return [RENDU, DEUX, SOURCE];
  return vue === "html" ? [{ ...RENDU, libelle: tr("Page"), titre: tr("La page, isolée et sans réseau") }, SOURCE] : [];
}

/** Il se modifie dans l'éditeur de la carte Code. */
export const estTexte = (vue: Vue): boolean => vue === "texte" || modesDe(vue).length > 0;

const MODELES: Record<string, { nom: string; ici: string }> = {
  "vue-3d": { nom: tr("Vue 3D"), ici: tr("dans Vue 3D") },
  "vue-2d": { nom: tr("Vue 2D"), ici: tr("dans Vue 2D") },
  electronique: { nom: tr("Électronique"), ici: tr("dans Électronique") },
};

/** Le modèle de carte qui montre déjà ce genre de fichier. */
export function modeleFichier(i: Pick<Infos, "modele">): { id: string; nom: string; ici: string } | null {
  const m = i.modele && MODELES[i.modele];
  return m ? { id: i.modele!, ...m } : null;
}

// ---- Aller à un endroit -----------------------------------------------------

const rang = (v: unknown) => (Number.isInteger(v) && (v as number) > 0 ? (v as number) : null);

/** L'endroit que demandent une page, une ligne ou un instant reçus d'ailleurs. */
export function endroitDe(d: { page?: unknown; ligne?: unknown; fin?: unknown; instant?: unknown }): Endroit {
  const [page, ligne] = [rang(d.page), rang(d.ligne)];
  return {
    ...(page && { page }),
    ...(ligne && { lignes: { de: ligne, a: Math.max(ligne, rang(d.fin) ?? ligne) } }),
    ...(typeof d.instant === "number" && d.instant >= 0 && { instant: d.instant }),
  };
}

/** Une autre carte ou un agent montre un endroit de ce fichier, sur le sujet
 * `projet/fichier` ; `null` : ce n'est pas pour cette carte. */
export function montrerIci(m: MessageBus, carte: string, chemin: string): Endroit | null {
  const { sujet, donnees, de, appel } = m.evenement as unknown as Evenement;
  if (sujet !== SUJET_FICHIER || appel || !m.cartes.includes(carte) || de.id === carte) return null;
  const d = donnees as ({ chemin?: unknown } & Parameters<typeof endroitDe>[0]) | null;
  return typeof d?.chemin === "string" && propre(d.chemin) === chemin ? endroitDe(d) : null;
}

/** « 1:24 », « 2:05:05 ». */
export function instantLu(secondes: number): string {
  const s = Math.floor(secondes);
  const deux = (n: number) => String(n).padStart(2, "0");
  const [h, m] = [Math.floor(s / 3600), Math.floor(s / 60) % 60];
  return h > 0 ? `${h}:${deux(m)}:${deux(s % 60)}` : `${m}:${deux(s % 60)}`;
}

export function lireInstant(texte: string): number | null {
  const m = /^(?:(\d+):)?(\d{1,2}):([0-5]\d)$/.exec(texte);
  return m && Number(m[1] ?? 0) * 3600 + Number(m[2]) * 60 + Number(m[3]);
}

// ---- Les liens d'un document ------------------------------------------------

/** Où mène un lien écrit dans le document `chemin` : un fichier du projet, un
 * titre de la page, une adresse du web ; `null` : nulle part où aller.
 * `a.rs:12` et `a.rs#L3-L9` mènent aux lignes du fichier. */
export function lienDe(chemin: string, cible: string): { chemin?: string; ancre?: string; adresse?: string; lignes?: Plage } | null {
  if (/^(https?:\/\/|mailto:)/i.test(cible)) return { adresse: cible };
  // Un nom avec un point ou un dossier : `tel:12` est un protocole.
  const m = /^([^:#]*[./][^:#]*)(?::|#L)([1-9]\d*)(?:-L?(\d+))?$/.exec(cible);
  if (m) {
    const de = Number(m[2]);
    const l = lienDe(chemin, m[1]);
    return l && { ...l, lignes: { de, a: Number(m[3] ?? de) } };
  }
  if (cible === "" || cible.startsWith("//") || /^[a-z][a-z0-9+.-]*:/i.test(cible)) return null;
  let lu: string;
  try {
    lu = decodeURIComponent(cible);
  } catch {
    return null;
  }
  const [vers, ancre] = lu.split("#", 2);
  if (!vers) return { ancre };
  // La racine : celle du projet, ou celle du dossier supplémentaire.
  const racine = /^\/dossiers\/[^/]+/.exec(chemin)?.[0] ?? "";
  const depart = vers.startsWith("/") ? "" : dossierDe(chemin).slice(racine.length);
  const noms: string[] = [];
  for (const n of `${depart}/${vers}`.split("/")) {
    if (n === "..") {
      if (noms.length === 0) return null;
      noms.pop();
    } else if (n && n !== ".") noms.push(n);
  }
  const va = racine ? [racine, ...noms].join("/") : noms.join("/");
  return ancre === undefined ? { chemin: va } : { chemin: va, ancre };
}

// ---- Versions ---------------------------------------------------------------

/** Une ligne du menu « Versions » : ce qui se relit d'une version. */
export interface RangVersion {
  version: Version;
  changement: Changement;
  cote: Cote;
  garde: boolean;
  /** Ce qu'il y avait avant le premier changement connu. */
  origine: boolean;
}

/** Les versions d'un fichier, telles que le menu les liste ; `toutes` : il n'y
 * en a pas de plus ancienne à charger. */
export function rangees(versions: Version[], chemin: string, toutes: boolean): RangVersion[] {
  const l = versions.flatMap((version): RangVersion[] => {
    const changement = version.fichiers.find((c) => c.chemin === chemin);
    if (!changement) return [];
    const cote = changement.genre === "supprime" ? "avant" : "apres";
    return [{ version, changement, cote, garde: changement.garde, origine: false }];
  });
  const premiere = l.at(-1);
  if (toutes && premiere?.garde && premiere.changement.genre === "modifie") l.push({ ...premiere, cote: "avant", origine: true });
  return l;
}

function parQui(a: Auteur): string {
  if (a.sorte === "dehors") return tr("hors de Binome");
  if (estMoi(a)) return tr("par toi");
  return a.sorte === "agent" && a.id === null ? tr("par plusieurs agents") : tr("par {nom}", { nom: a.nom });
}

/** Quand elle date : le jour ne se dit que s'il n'est pas celui de `maintenant`. */
function dateDe(r: RangVersion, maintenant: number) {
  const d = new Date(r.version.quand);
  return {
    duJour: d.toDateString() === new Date(maintenant).toDateString(),
    heure: d.toLocaleTimeString(region(), { hour: "2-digit", minute: "2-digit" }),
    jour: d.toLocaleDateString(region(), { day: "numeric", month: "long", year: "numeric" }),
  };
}

/** « Version de 14:32, par Assistant » : ce que dit le bandeau. */
export function apresVersion(r: RangVersion, maintenant = Date.now()): string {
  if (r.origine) return tr("Avant le premier changement connu");
  const { duJour, heure, jour } = dateDe(r, maintenant);
  const auteur = parQui(r.version.auteur);
  if (r.cote === "avant")
    return duJour
      ? tr("Avant sa suppression à {heure}, {auteur}", { heure, auteur })
      : tr("Avant sa suppression le {jour}, {heure}, {auteur}", { jour, heure, auteur });
  return duJour ? tr("Version de {heure}, {auteur}", { heure, auteur }) : tr("Version du {jour}, {heure}, {auteur}", { jour, heure, auteur });
}

/** « Version de 14:32 remis. » : ce qui se dit après le retour. */
export function versionRemise(r: RangVersion, maintenant = Date.now()): string {
  if (r.origine) return tr("L'état d'avant le premier changement remis.");
  const { duJour, heure, jour } = dateDe(r, maintenant);
  if (r.cote === "avant")
    return duJour ? tr("Avant sa suppression à {heure} remis.", { heure }) : tr("Avant sa suppression le {jour} remis.", { jour });
  return duJour ? tr("Version de {heure} remis.", { heure }) : tr("Version du {jour} remis.", { jour });
}

// ---- Ce que montrait la carte -----------------------------------------------

export interface VueGardee {
  mode?: Mode;
  /** « page » et « largeur » s'ajustent à la carte ; un nombre : l'échelle. */
  zoom?: number | "page" | "largeur";
  page?: number;
  /** La position dans la page ou l'image. */
  x?: number;
  y?: number;
  instant?: number;
}

const cle = (projet: string, carte: string) => `binome.fichier.${projet}.${carte}`;

export function vueFichierGardee(projet: string, carte: string, chemin: string): VueGardee {
  try {
    const g = JSON.parse(localStorage.getItem(cle(projet, carte))!) as { chemin: string; vue: VueGardee };
    return g.chemin === chemin ? g.vue : {};
  } catch {
    return {};
  }
}

/** Ajoute à ce que ce navigateur retient de la carte. */
export function garderVueFichier(projet: string, carte: string, chemin: string, plus: VueGardee) {
  const vue = { ...vueFichierGardee(projet, carte, chemin), ...plus };
  try {
    localStorage.setItem(cle(projet, carte), JSON.stringify({ chemin, vue }));
  } catch {
    // Stockage plein ou refusé : la carte repart du début, rien de plus.
  }
}
