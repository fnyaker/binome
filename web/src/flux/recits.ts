// Les exécutions des flux, telles que le moteur les raconte (docs/flux.md § 6).

import type { ElementJSON } from "../schema";
import { type Champ, type Flux, identifiant, questionDe } from "./modele";
import { region, tr } from "../langues/langue";

export type Etat = "attente" | "en-cours" | "reussie" | "refusee" | "echouee" | "arretee" | "interrompue";
export type EtatEtape = "en-cours" | "pause" | "humain" | "finie" | "echouee" | "arretee";

export interface Passage {
  debut: string;
  /** En secondes, une fois finie. */
  duree?: number;
  entree?: unknown;
  sortie?: unknown;
  erreur?: string;
  /** La sortie de l'étape qui a été prise. */
  branche?: string;
  /** Le message où l'agent répond. */
  message?: string;
  /** Rendu tel quel : l'étape ne s'est pas refaite. */
  repris?: boolean;
}
export interface Etape {
  etat: EtatEtape;
  fois: number;
  passages: Passage[];
}
export interface Demande {
  etape: string;
  titre: string;
  genre: "saisie" | "validation";
  texte: string;
  champs: Champ[] | null;
  /** La recette à regarder avant de répondre. */
  apercu?: string;
  debut: string;
}
export interface Recit {
  id: string;
  flux: string;
  nom: string;
  etat: Etat;
  debut: string;
  duree?: number;
  origine: { genre: string; nom?: string; canal?: string };
  parent?: string;
  /** L'exécution qu'elle rejoue, et l'étape d'où elle est repartie. */
  rejoue?: { execution: string; depuis?: string };
  entree?: unknown;
  sortie?: unknown;
  erreur?: string;
  /** Le flux tel qu'il était ; seulement quand on demande le détail. */
  definition?: Flux;
  etapes: Record<string, Etape>;
  demandes?: Demande[];
}

/** L'annonce du moteur. */
export interface MessageFlux {
  executions: Recit[];
  /** Tout ce qu'il a, et non ce qui vient de changer. */
  complet: boolean;
}

/** Ce qu'on garde en mémoire : l'historique complet se demande au moteur. */
const GARDEES = 200;

/** Les exécutions, la plus récente d'abord, une fois l'annonce reçue. */
export function recevoir(avant: Recit[], m: MessageFlux): Recit[] {
  const neuves = new Map(m.executions.map((e) => [e.id, e]));
  const reste = m.complet ? [] : avant.filter((e) => !neuves.has(e.id));
  return [...neuves.values(), ...reste].sort((a, b) => b.debut.localeCompare(a.debut) || a.id.localeCompare(b.id)).slice(0, GARDEES);
}

export const enCours = (r: Pick<Recit, "etat">): boolean => r.etat === "attente" || r.etat === "en-cours";

const ETATS: Record<Etat, string> = {
  attente: tr("Attend son tour"),
  "en-cours": tr("En cours"),
  reussie: tr("Réussi"),
  refusee: tr("Refusé"),
  echouee: tr("Échoué"),
  arretee: tr("Arrêté"),
  interrompue: tr("Interrompu"),
};
/** L'état d'une exécution ; une question posée, ou une étape prête qui attend
 * son départ, passe devant. */
export const direEtat = (r: Pick<Recit, "etat" | "demandes"> & Partial<Pick<Recit, "etapes">>): string => {
  const attend = (r.demandes?.length ?? 0) > 0 || Object.values(r.etapes ?? {}).some((e) => e.etat === "pause");
  return enCours(r) && attend ? tr("T'attend") : ETATS[r.etat];
};

const ETATS_ETAPE: Record<EtatEtape, string> = {
  "en-cours": tr("En cours"),
  pause: tr("Prête"),
  humain: tr("T'attend"),
  finie: tr("Finie"),
  echouee: tr("Échouée"),
  arretee: tr("Arrêtée"),
};
export const direEtape = (e: Etape): string => 
  e.fois > 1 ? tr("{etat}, {fois} fois", { etat: ETATS_ETAPE[e.etat], fois: e.fois }) : ETATS_ETAPE[e.etat];

/** « 0,4 s », « 12 s », « 3 min 05 s », « 2 h 10 min ». */
export function direDuree(s: number): string {
  if (s < 10) return `${(Math.floor(s * 10) / 10).toLocaleString(region())} s`;
  const n = Math.floor(s);
  if (n < 60) return `${n} s`;
  const deux = (x: number) => String(x).padStart(2, "0");
  if (n < 3600) return `${Math.floor(n / 60)} min ${deux(n % 60)} s`;
  return `${Math.floor(n / 3600)} h ${deux(Math.floor((n % 3600) / 60))} min`;
}

/** Ce qui l'a lancée. */
export function direOrigine(o: Recit["origine"], flux: string): string {
  switch (o.genre) {
    case "main":
      return tr("à la main");
    case "agent":
    case "outil":
      return o.nom ? tr("par {nom}", { nom: o.nom }) : tr("par un agent");
    case "carte":
      return o.nom ? tr("par la carte « {nom} »", { nom: o.nom }) : tr("par la carte");
    case "flux":
      return o.nom ? tr("par le flux « {nom} »", { nom: o.nom }) : tr("par le flux");
    case "essai":
      return tr("essai d'une étape");
    case "commande":
      return tr("par /{commande}", { commande: identifiant(flux) });
    case "avant_push":
      return tr("avant un envoi de code");
    case "version_montree":
      return o.nom ? tr("version montrée par {nom}", { nom: o.nom }) : tr("version montrée");
    case "apres_commit":
      return o.nom ? tr("après le commit « {nom} »", { nom: o.nom }) : tr("après le commit");
    case "appel_exterieur":
      return tr("par un appel de l'extérieur");
    case "fin_de_tour":
      return o.nom ? tr("fin du tour de {nom}", { nom: o.nom }) : tr("fin d'un tour");
    case "minuteur":
      return tr("par le minuteur");
    case "evenement":
      return o.nom ? tr("événement « {nom} »", { nom: o.nom }) : tr("événement");
    case "element":
      return o.nom ? tr("changement de « {nom} »", { nom: o.nom }) : tr("changement de");
    case "fichier":
      return tr("changement d'un fichier");
    default:
      return o.genre;
  }
}

/** Une question d'un flux, avec de quoi y répondre. */
export interface Question extends Demande {
  execution: string;
  flux: string;
  nom: string;
}

/** Les questions que les flux posent à l'humain, la plus ancienne d'abord. */
export function questions(recits: Recit[]): Question[] {
  return recits
    .filter(enCours)
    .flatMap((r) => (r.demandes ?? []).map((d) => ({ ...d, execution: r.id, flux: r.flux, nom: r.nom })))
    .sort((a, b) => a.debut.localeCompare(b.debut));
}

/** La carte du canevas qui pose cette question, s'il y en a une. */
export function carteDe(q: Pick<Question, "execution" | "etape">, elements: Record<string, ElementJSON>): string | null {
  const c = Object.entries(elements).find(([, e]) => {
    const d = questionDe(e);
    return d?.execution === q.execution && d.etape === q.etape;
  });
  return c?.[0] ?? null;
}

/** Une valeur, telle qu'on la lit : un texte tel quel, sinon son JSON. */
export function enTexte(v: unknown): string {
  if (v === undefined || v === null) return "";
  return typeof v === "string" ? v : JSON.stringify(v, null, 2);
}

/** La dernière exécution de chaque flux. */
export function dernieres(recits: Recit[]): Record<string, Recit> {
  const out: Record<string, Recit> = {};
  for (const r of recits) out[r.flux] ??= r;
  return out;
}

/** Ce que l'éditeur montre déjà, ou que l'histoire dit ailleurs. */
const REGLAGES = ["agent", "neuf", "copie", "role", "serveur", "harness", "modele", "effort", "champs", "essais", "delai", "langage", "code", "crates", "dossier", "carte", "portee", "declencheur"];

/** Ce qu'une étape a reçu, sans ses réglages. `depart` : ce qu'on a donné au
 * flux, où une valeur seule garde son nom. */
export function recu(entree: unknown, depart = false): unknown {
  if (typeof entree !== "object" || entree === null || Array.isArray(entree)) return entree ?? undefined;
  const reste = Object.entries(entree).filter(([c]) => (depart ? c !== "declencheur" : !REGLAGES.includes(c)));
  if (reste.length === 0) return undefined;
  return reste.length === 1 && !depart ? reste[0][1] : Object.fromEntries(reste);
}
