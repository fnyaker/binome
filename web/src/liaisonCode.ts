// Le lien entre le fil et la carte Code (docs/code.md § 1 et 3) : ouvrir dans
// la carte un fichier cité par un outil, joindre au message un passage choisi.
// La page du projet sait où est la carte et où est le fil : elle s'y branche.

import { createSignal } from "solid-js";

import type { ContextItem } from "./chat";
import { type Cible, type Resultat, absente, cibleDe } from "./connaissances";
import type { Endroit } from "./fichier";
import type { Avec } from "./plugins";
import type { ProjectSync } from "./sync";
import { tr } from "./langues/langue";

export interface Plage {
  de: number;
  a: number;
}

/** Un fichier à montrer dans une carte ; `n` change à chaque demande. */
export interface DemandeCode {
  n: number;
  carte: string;
  chemin: string;
  lignes?: Plage;
}

interface Branches {
  /** Trouve (ou pose) la carte Code, y va et y ouvre le fichier. */
  ouvrir: (chemin: string, lignes?: Plage) => void;
  /** Joint un passage au message en cours, avec son image s'il en a une. */
  citer: (item: ContextItem, images: File[]) => void;
  /** Ouvre le fil, prêt à écrire. */
  parler: () => void;
  /** Le réglage « Versions des fichiers » est à zéro. */
  sansHistorique: () => boolean;
  /** Montre un fichier dans sa carte Fichier ; il n'en a pas : elle se pose. */
  enCarte: (chemin: string, endroit?: Endroit) => void;
  /** Va à une carte, un document, un message, une note de mémoire ou une conversation importée. */
  aller: (c: Exclude<Cible, { t: "fichier" }>) => void;
  /** Ouvre un fichier dans la carte de ce modèle livré, posée près de `pres`. */
  modele: (id: string, chemin: string, pres?: string) => Promise<void>;
  /** Ouvre un fichier dans la carte d'un plugin allumé, posée près de `pres`. */
  avecPlugin: (avec: Pick<Avec, "modele" | "parametre">, chemin: string, pres: string) => Promise<void>;
  /** Ce projet donne sa copie à chaque agent (docs/copies.md). */
  enCopie: () => boolean;
  /** Ouvre les réglages du projet sur celui-ci. */
  regler: (reglage: string) => void;
  /** Ouvre les réglages de l'application sur celui-ci. */
  reglerApplication: (reglage: string) => void;
  /** Le projet est archivé. */
  archive: () => boolean;
}

/** Une carte Fichier va à un endroit ; `n` change à chaque demande. */
export interface DemandeFichier {
  n: number;
  carte: string;
  endroit: Endroit;
}

function creerLiaison() {
  const [demande, setDemande] = createSignal<DemandeCode | null>(null);
  const [demandeFichier, setDemandeFichier] = createSignal<DemandeFichier | null>(null);
  const [noteVoulue, setNoteVoulue] = createSignal<{ carte: string; id: string } | null>(null);
  const [conversationVoulue, setConversationVoulue] = createSignal<{ carte: string; id: string; message: number } | null>(null);
  const [aChercher, setAChercher] = createSignal<string | null>(null);
  let branches: Branches | null = null;
  return {
    demande,
    montrer: (carte: string, chemin: string, lignes?: Plage) =>
      setDemande((d) => ({ n: (d?.n ?? 0) + 1, carte, chemin, lignes })),
    demandeFichier,
    montrerFichier: (carte: string, endroit: Endroit) =>
      setDemandeFichier((d) => ({ n: (d?.n ?? 0) + 1, carte, endroit })),
    /** La carte Connaissances dont le champ attend la main ; `null` : aucune. */
    aChercher,
    chercherDans: (carte: string | null) => setAChercher(carte),
    /** La note de mémoire qu'une carte Connaissances doit montrer ; `null` : aucune. */
    noteVoulue,
    montrerNote: (n: { carte: string; id: string } | null) => setNoteVoulue(n),
    /** La conversation importée qu'une carte Connaissances doit ouvrir ; `null` : aucune. */
    conversationVoulue,
    montrerConversation: (c: { carte: string; id: string; message: number } | null) => setConversationVoulue(c),
    brancher(b: Branches) {
      branches = b;
    },
    ouvrir: (chemin: string, lignes?: Plage) => branches?.ouvrir(chemin, lignes),
    citer: (item: ContextItem, images: File[] = []) => branches?.citer(item, images),
    enCarte: (chemin: string, endroit?: Endroit) => branches?.enCarte(chemin, endroit),
    aller: (c: Exclude<Cible, { t: "fichier" }>) => branches?.aller(c),
    modele: (id: string, chemin: string, pres?: string) => branches?.modele(id, chemin, pres),
    avecPlugin: (avec: Pick<Avec, "modele" | "parametre">, chemin: string, pres: string) => branches?.avecPlugin(avec, chemin, pres),
    parler: () => branches?.parler(),
    sansHistorique: () => branches?.sansHistorique() ?? false,
    enCopie: () => branches?.enCopie() ?? false,
    regler: (reglage: string) => branches?.regler(reglage),
    reglerApplication: (reglage: string) => branches?.reglerApplication(reglage),
    archive: () => branches?.archive() ?? false,
  };
}

/** Pourquoi un résultat de la recherche ne s'ouvre pas ; `null` : il s'ouvre. */
export function raisonFermee(sync: ProjectSync, r: Resultat): string | null {
  const c = cibleDe(r);
  const { elements, documents } = sync.state;
  return c ? absente(c, { elements, documents }) : tr("Cette source ne s'ouvre pas d'ici.");
}

/** Va à la source d'un résultat. */
export function ouvrirSource(sync: ProjectSync, r: Resultat) {
  const c = cibleDe(r)!;
  if (c.t === "fichier") liaisonDe(sync).enCarte(c.chemin, c.endroit);
  else liaisonDe(sync).aller(c);
}

const parProjet = new WeakMap<ProjectSync, ReturnType<typeof creerLiaison>>();

export function liaisonDe(sync: ProjectSync) {
  let l = parProjet.get(sync);
  if (!l) parProjet.set(sync, (l = creerLiaison()));
  return l;
}

/** Ce que montrait une carte Code, gardé par ce navigateur. */
export interface VueCode {
  onglet: "fichiers" | "changements" | "copies" | "git" | "github";
  chemin: string | null;
  suivre: boolean;
  /** Les dossiers dépliés. */
  ouverts: string[];
}

const cle = (projet: string, carte: string) => `binome.code.${projet}.${carte}`;

export function vueCodeGardee(projet: string, carte: string): VueCode {
  const depart: VueCode = { onglet: "fichiers", chemin: null, suivre: true, ouverts: [] };
  try {
    return { ...depart, ...JSON.parse(localStorage.getItem(cle(projet, carte))!) };
  } catch {
    return depart;
  }
}

export function garderVueCode(projet: string, carte: string, v: VueCode) {
  try {
    localStorage.setItem(cle(projet, carte), JSON.stringify(v));
  } catch {
    // Stockage plein ou refusé : la carte repart du début, rien de plus.
  }
}
