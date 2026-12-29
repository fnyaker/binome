// Installer un harness et s'y connecter, vus de l'interface
// (docs/harness-serveur.md § 4) : ce qui se calcule sans la page.

import { urlPrise } from "./terminal";
import { tr } from "./langues/langue";

/** Une façon de se connecter ; les textes viennent du moteur. */
export interface Voie {
  id: string;
  nom: string;
  parcours: "codeSurLaPage" | "codeAColler" | "lien" | "menu";
  explication: string;
  /** Ce qui peut empêcher la page de revenir au serveur. */
  retour: string | null;
}

/** Un harness du catalogue, installé ou non. */
export interface HarnessConnu {
  id: string;
  nom: string;
  editeur: string;
  installe: boolean;
  version: string | null;
  /** `null` : l'installeur ne donne que sa dernière version. */
  aInstaller: string | null;
  /** Un paquet npm, ou l'adresse d'un installeur. */
  source: string;
  /** `commencee` : faux tant qu'une autre passe avant. */
  installation: { commencee: boolean; lignes: string[] } | null;
  echec: { annulee: boolean; quoi: string; remede: string; lignes: string[] } | null;
  /** Une autre copie, que Binome trouve avant celle-ci. */
  masqueePar: string | null;
  compte: "connecte" | "nonConnecte" | "inconnu" | null;
  /** L'état du compte se relit. */
  lecture: boolean;
  /** Le terminal de sa connexion est ouvert. */
  connexion: boolean;
  voies: Voie[];
  note: string | null;
  /** À lire avant même de l'installer. */
  avis: string | null;
  /** Les conditions d'un abonnement, s'il y en a à lire. */
  abonnement: string | null;
  /** L'usage de l'abonnement a des limites à lire avant. */
  prudence: boolean;
}

/** `GET /api/harnesses/catalogue`. `refus` : pourquoi cet appareil ne peut rien
 * lancer ; `null` : il le peut. */
export interface Catalogue {
  refus: string | null;
  harness: HarnessConnu[];
}

/** Au-delà, la liste de ce qui s'installe se replie. */
const REPLI = 4;

/** Ceux qui s'installent encore, ou que la détection n'a pas encore vus. */
export function aInstaller(c: Catalogue, vus: string[]): HarnessConnu[] {
  return c.harness.filter((h) => !vus.includes(h.id));
}

/** Quelque chose bouge encore : l'écran se relit. */
export function enMouvement(c: Catalogue, vus: string[]): boolean {
  return c.harness.some((h) => h.installation || h.lecture || h.connexion || (h.installe && !vus.includes(h.id)));
}

/** Longue, à côté de harness déjà là, et sans rien à y suivre, elle se replie. */
export function repliee(liste: HarnessConnu[], vus: string[]): boolean {
  return vus.length > 0 && liste.length > REPLI && !liste.some((h) => h.installation || h.echec?.annulee === false);
}

/** D'où il vient, et à quelle version. */
export function provenance(h: HarnessConnu): string {
  const version = h.aInstaller ? tr("version {aInstaller}", { aInstaller: h.aInstaller }) : tr("dernière version");
  const url = /^https:\/\/([^/]+)/.exec(h.source);
  return url ? tr("installeur de {valeur}, {version}", { valeur: url[1], version }) : tr("npm, {version}", { version });
}

/** Où en est son installation, en une ligne. */
export function direInstallation(i: NonNullable<HarnessConnu["installation"]>): string {
  if (!i.commencee) return tr("En attente : une autre installation finit d'abord.");
  return i.lignes.at(-1) ?? tr("Démarrage…");
}

export function direCompte(h: HarnessConnu): string {
  if (h.compte === "connecte") return tr("Compte connecté");
  if (h.lecture) return tr("Compte : vérification…");
  return h.compte === "nonConnecte" ? tr("Aucun compte connecté") : tr("Compte : ce harness ne dit pas s'il est connecté");
}

/** Le programme de connexion est fini : et maintenant ? */
export function direFin(h: HarnessConnu): string {
  if (h.lecture) return tr("Le programme est fini. Vérification du compte…");
  if (h.compte === "connecte") return tr("Le programme est fini, et le compte est connecté.");
  if (h.compte === "nonConnecte") return tr("Le programme est fini, mais aucun compte n'est connecté : lire ce qu'il en dit, puis recommencer.");
  return tr("Le programme est fini. Ce harness ne dit pas s'il est connecté : un message à un agent le montrera.");
}

/** Une ligne de l'écran d'un terminal (xterm). */
interface LigneEcran {
  isWrapped: boolean;
  translateToString(rogner?: boolean): string;
}

/** Ce que montre un terminal, une adresse coupée au bord recollée : par lui
 * (`isWrapped`), ou par un programme qui compte lui-même ses colonnes. */
export function texteEcran(ecran: { length: number; getLine(i: number): LigneEcran | undefined }, cols: number): string {
  let texte = "";
  // Stryker disable next-line BooleanLiteral: sans texte avant la première ligne, il n'y a rien à recoller.
  let pleine = false;
  for (let i = 0; i < ecran.length; i++) {
    const ligne = ecran.getLine(i)!;
    const vue = ligne.translateToString(true);
    const suite = ligne.isWrapped || (pleine && /https:\/\/\S+$/.test(texte) && /^\S/.test(vue));
    texte += suite || i === 0 ? vue : `\n${vue}`;
    pleine = vue.length >= cols;
  }
  return texte;
}

const ADRESSE = /https:\/\/[^\s"'<>│]+/g;

/** Les dernières adresses montrées, sans doublon ; un point final n'en est pas. */
export function adresses(texte: string): string[] {
  const vues = (texte.match(ADRESSE) ?? []).map((a) => a.replace(/[.,;:!)\]]+$/, ""));
  return [...new Set(vues)].slice(-2);
}

/** Le dernier code à recopier sur la page (« WXYZ-1234 »). */
export function codeMontre(texte: string): string | null {
  // Stryker disable next-line StringLiteral: par quoi remplacer une adresse, pourvu que ce ne soit pas un code.
  return texte.replace(ADRESSE, "").match(/\b[A-Z0-9]{4,5}-[A-Z0-9]{4,5}\b/g)?.at(-1) ?? null;
}

/** Le site d'une adresse, pour nommer son bouton. */
export const site = (adresse: string) => adresse.slice("https://".length).split(/[/?#]/)[0];

export const urlConnexion = (id: string) => urlPrise(`harnesses/${id}/connexion`);
