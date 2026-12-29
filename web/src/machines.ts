// Les machines reliées à ce Binome (docs/connecteur.md) : ce que montre la rubrique
// « Machines » des réglages.

import { vuIlYA } from "./acces";
import { duree } from "./activite";
import type { ArretMachine, CodeMachine, Machine } from "./api";
import { tr, trn } from "./langues/langue";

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
  const memoire = memoireMo < 1024 ? tr("{memoireMo} Mo", { memoireMo }) : tr("{floor} Go", { floor: Math.floor(memoireMo / 1024) });
  return [
    coeurs > 0 && trn(coeurs, "{n} cœur", "{n} cœurs"),
    memoireMo > 0 && tr("{memoire} de mémoire", { memoire }),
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
    ? a.total > 1
      ? tr("Dernier envoi du projet « {projet} » ({rang} sur {total})", { projet: a.projet, rang: a.faits + 1, total: a.total })
      : tr("Dernier envoi du projet « {projet} »", { projet: a.projet })
    : tr("Arrêt de ce qui y tourne");
  let texte = tr("Tu peux éteindre ce {quoi}.", { quoi });
  if (etape.genre === "bloque") texte = tr("{envoi} bloqué : {raison}", { envoi, raison: etape.raison });
  else if (etape.genre === "enCours") texte = depuis >= LONG ? tr("{envoi}, depuis {duree}…", { envoi, duree: duree(depuis) }) : `${envoi}…`;
  return {
    texte,
    bloque,
    forcer: bloque || (etape.genre === "enCours" && depuis >= LONG),
    pret: etape.genre === "pret",
    restes: a.restes.map((r) => {
      const autres = r.nombre - r.fichiers.length;
      const cites = r.fichiers.join(", ");
      const fichiers = autres > 0 ? trn(autres, "{fichiers} et {n} autre", "{fichiers} et {n} autres", { fichiers: cites }) : cites;
      const { projet, raison } = r;
      return fichiers ? tr("{projet} : {raison} ({fichiers}).", { projet, raison, fichiers }) : tr("{projet} : {raison}.", { projet, raison });
    }),
  };
}
