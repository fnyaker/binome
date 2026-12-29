// Ce que valent les tests du projet dans le temps (docs/qualite.md) : chaque
// passage complet, et les bugs qu'ils ont laissé passer.

import { direDuree } from "./flux/recits";
import { tr, trn } from "./langues/langue";

export type GenreBug = "inconnu" | "exemple" | "limites" | "parcours" | "image" | "moment" | "autre";

export interface Mesure {
  quand: string;
  version: string;
  etat: "reussis" | "echoues";
  /** En secondes. */
  duree: number;
  tests: number;
  creux: number;
  instable: boolean;
  /** Petits défauts essayés, et ceux qu'aucun test n'a vus. */
  defauts: number;
  survivants: number;
}

export interface Bug {
  id: string;
  quand: string;
  resume: string;
  genre: GenreBug;
  /** Le test qui l'attrape maintenant ; vide : pas encore. */
  test: string;
}

/** Du plus ancien au plus récent. */
export interface Qualite {
  mesures: Mesure[];
  bugs: Bug[];
}

/** Au-delà, les barres sont trop fines. */
export const BARRES_MAX = 40;

/** Quelle sorte de test aurait dû attraper un bug. */
export const GENRES: Record<GenreBug, string> = {
  inconnu: tr("pas encore dit"),
  exemple: tr("un exemple simple"),
  limites: tr("une valeur limite ou au hasard"),
  parcours: tr("un parcours complet"),
  image: tr("une image comparée"),
  moment: tr("l'ordre ou les délais"),
  autre: tr("autre chose"),
};

/** Cette carte montre-t-elle la qualité des tests ? */
export const estQualite = (el: { manifeste?: unknown }): boolean =>
  (el.manifeste as { qualite?: unknown } | null | undefined)?.qualite === true;

const direLa = (secondes: number) => (secondes < 1 ? tr("moins d'une seconde") : direDuree(secondes));

export function direMesure(m: Mesure): string {
  const duree = direLa(m.duree);
  const resultat = m.etat === "reussis" ? tr("Réussis en {duree}", { duree }) : tr("Échoués en {duree}", { duree });
  return m.instable ? tr("{resultat}, autre résultat sur le même code", { resultat }) : resultat;
}

const direTestsDesBugs = (bugs: number, nus: number): string =>
  !bugs ? tr("aucun signalé") : nus ? tr("dont {nombre} sans test", { nombre: nus }) : tr("attrapés par un test depuis");

/** Les chiffres du haut de la carte, chacun avec ce qu'il veut dire. */
export function chiffres(q: Qualite): { nom: string; valeur: string; detail: string }[] {
  const recentes = q.mesures.slice(-BARRES_MAX);
  const derniere = recentes.at(-1);
  const instables = recentes.filter((m) => m.instable).length;
  const eprouvee = q.mesures.findLast((m) => m.defauts > 0);
  const nus = q.bugs.filter((b) => !b.test).length;
  return [
    { nom: tr("Tests"), valeur: derniere ? `${derniere.tests}` : "?", detail: derniere ? direMesure(derniere) : tr("jamais lancés") },
    { nom: tr("Semblent creux"), valeur: derniere ? `${derniere.creux}` : "?", detail: tr("ne vérifient rien") },
    {
      nom: tr("Défauts attrapés"),
      valeur: eprouvee ? tr("{attrapes} sur {total}", { attrapes: eprouvee.defauts - eprouvee.survivants, total: eprouvee.defauts }) : "?",
      detail: eprouvee ? tr("glissés dans le code changé") : tr("pas encore essayé"),
    },
    { nom: tr("Résultats instables"), valeur: `${instables}`, detail: trn(recentes.length, "sur {n} passage||des tests", "sur {n} passages") },
    { nom: tr("Bugs échappés"), valeur: `${q.bugs.length}`, detail: direTestsDesBugs(q.bugs.length, nus) },
  ];
}

const dureeMax = (l: Mesure[]) => Math.max(...l.map((m) => m.duree));

/** La durée de la barre la plus haute. */
export const plusLong = (q: Qualite): string => direLa(dureeMax(q.mesures.slice(-BARRES_MAX)));

/** Les derniers passages en barres : leur hauteur, de 0 à 100, est leur durée. */
export function barres(q: Qualite): { mesure: Mesure; hauteur: number }[] {
  const l = q.mesures.slice(-BARRES_MAX);
  const max = dureeMax(l);
  // Même le plus court se voit.
  return l.map((mesure) => ({ mesure, hauteur: Math.max(4, Math.round((mesure.duree / (max || 1)) * 100)) }));
}

/** Ce qui aurait dû attraper les bugs, du plus fréquent au moins fréquent. */
export function parGenre(q: Qualite): { genre: GenreBug; nombre: number }[] {
  const n = new Map<GenreBug, number>();
  for (const b of q.bugs) n.set(b.genre, (n.get(b.genre) ?? 0) + 1);
  return [...n].map(([genre, nombre]) => ({ genre, nombre })).sort((a, b) => b.nombre - a.nombre);
}
