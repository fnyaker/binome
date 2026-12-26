// Ce que la carte Fichier donne à chaque façon de montrer un fichier.

import { type JSX, onCleanup } from "solid-js";

import type { CodeApi } from "../../codeApi";
import type { Endroit, Infos, Source, VueGardee } from "../../fichier";
import type { FichierApi } from "../../fichierApi";
import type { Plage } from "../../liaisonCode";
import type { ProjectSync } from "../../sync";
import type { Annoter } from "./annoter";

export interface ContexteFichier {
  sync: ProjectSync;
  id: string;
  chemin: string;
  api: FichierApi;
  code: CodeApi;
  /** Ce qui se montre à présent : le disque, ou une version. */
  infos: () => Infos;
  source: () => Source | null;
  etroit: () => boolean;
  annoter: Annoter;
  /** Le fichier du disque s'annote ; une version ou un projet en lecture seule, non. */
  annotable: () => boolean;
  /** Où les vues rangent leurs commandes. */
  barre: () => HTMLElement | undefined;
  seule: () => boolean;
  /** Ce que ce navigateur a retenu de la carte, et de quoi y ajouter. */
  gardee: () => VueGardee;
  garder: (plus: VueGardee) => void;
  /** Un endroit où aller ; `n` change à chaque demande. */
  endroit: () => { n: number; endroit: Endroit } | null;
  dire: (texte: string, geste?: { libelle: string; agir: () => void }) => void;
  echouer: (e: unknown) => void;
  /** Le fichier d'un lien, dans sa propre carte. */
  ouvrir: (chemin: string, lignes?: Plage) => void;
}

/** Une façon de montrer un fichier. */
export type VueFichier = (props: { f: ContexteFichier }) => JSX.Element;

/** Le calme attendu avant de retenir la place : un défilement en dit cent. */
const CALME_MS = 300;

/** Retient la place d'une vue une fois le geste fini, ou quand elle s'en va. */
export function creerPlace(f: ContexteFichier) {
  let enAttente: VueGardee | undefined;
  let minuteur: ReturnType<typeof setTimeout> | undefined;
  const ranger = () => {
    clearTimeout(minuteur);
    if (enAttente) f.garder(enAttente);
    enAttente = undefined;
  };
  window.addEventListener("pagehide", ranger);
  onCleanup(() => {
    window.removeEventListener("pagehide", ranger);
    ranger();
  });
  return (place: VueGardee) => {
    enAttente = place;
    clearTimeout(minuteur);
    minuteur = setTimeout(ranger, CALME_MS);
  };
}
