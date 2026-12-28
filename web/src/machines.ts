// Les machines reliées à ce Binome (docs/connecteur.md) : ce que montre la rubrique
// « Machines » des réglages.

import { vuIlYA } from "./acces";
import { duree } from "./activite";
import type { ArretMachine, CodeMachine, Machine } from "./api";

/** Un worker est une machine sans personne devant (docs/workers.md). */
export const sorte = (m: Machine) => (m.worker ? "worker" : "PC");

/** Les commandes à coller sur un PC à relier : celle qui y installe Binome (absente si ce
 * Binome-ci n'y marcherait pas), et celle d'un PC qui l'a déjà. `tous` : il accepte tous
 * les projets, sinon aucun. */
export function commandesPc(code: CodeMachine, tous: boolean): { neuf: string | null; deja: string } {
  const projets = `--projets ${tous ? "tous" : "aucun"}`;
  return {
    neuf: code.telecharge ? `${code.commande} ${projets}` : null,
    deja: `binome connecter '${code.invitation}' ${projets}`,
  };
}

/** Ce qu'offre une machine, s'il est connu, et quand elle était là si elle n'y
 * est plus. */
export function details(m: Machine, maintenant = Date.now()): string {
  const { coeurs, memoireMo } = m.moyens;
  const memoire = memoireMo < 1024 ? `${memoireMo} Mo` : `${Math.floor(memoireMo / 1024)} Go`;
  return [
    coeurs > 0 && `${coeurs} cœur${coeurs > 1 ? "s" : ""}`,
    memoireMo > 0 && `${memoire} de mémoire`,
    !m.reliee && vuIlYA(m.vueLe, maintenant),
  ]
    .filter(Boolean)
    .join(", ");
}

/** Le PC qu'on vient d'ajouter, une fois relié. */
export const arrivee = (avant: Machine[], apres: Machine[]): Machine | null =>
  apres.find((m) => m.reliee && !avant.some((a) => a.id === m.id)) ?? null;

/** Une machine qui n'a pas changé garde sa ligne à l'écran : la relire toutes les
 * deux secondes n'y défait pas un clic en cours. */
export const garder = (avant: Machine[], apres: Machine[]): Machine[] =>
  apres.map((m) => avant.find((a) => JSON.stringify(a) === JSON.stringify(m)) ?? m);

/** Un envoi plus long mérite qu'on propose de s'en passer, en ms. */
const LONG = 15_000;

export interface VueArret {
  /** Où en est l'arrêt de ce PC. */
  texte: string;
  /** Rien n'avance sans l'humain. */
  bloque: boolean;
  /** Proposer d'arrêter sans finir. */
  forcer: boolean;
  pret: boolean;
  /** Ce qui reste là-bas, une ligne chacun. */
  restes: string[];
}

export function vueArret(a: ArretMachine, quoi: string, maintenant = Date.now()): VueArret {
  const depuis = maintenant - Date.parse(a.depuis);
  const { etape } = a;
  const bloque = etape.genre === "bloque";
  const envoi = a.projet
    ? `Dernier envoi du projet « ${a.projet} »${a.total > 1 ? ` (${a.faits + 1} sur ${a.total})` : ""}`
    : "Arrêt de ce qui y tourne";
  let texte = `Tu peux éteindre ce ${quoi}.`;
  if (etape.genre === "bloque") texte = `${envoi} bloqué : ${etape.raison}`;
  else if (etape.genre === "enCours") texte = depuis >= LONG ? `${envoi}, depuis ${duree(depuis)}…` : `${envoi}…`;
  return {
    texte,
    bloque,
    forcer: bloque || (etape.genre === "enCours" && depuis >= LONG),
    pret: etape.genre === "pret",
    restes: a.restes.map((r) => {
      const autres = r.nombre - r.fichiers.length;
      const fichiers = r.fichiers.join(", ") + (autres > 0 ? ` et ${autres} autre${autres > 1 ? "s" : ""}` : "");
      return `${r.projet} : ${r.raison}${fichiers && ` (${fichiers})`}.`;
    }),
  };
}
