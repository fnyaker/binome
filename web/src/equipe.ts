// La carte Équipe (docs/couts.md) : qui a créé qui, ce que chacun coûte, les
// budgets et ce qui reste des abonnements. Ici, les calculs et les mots.

import type { ProjectAgent } from "./api";
import { region, tr } from "./langues/langue";

export type Periode = "day" | "week" | "month" | "total";

/** Une somme de tours, telle que le moteur la compte. */
export interface Somme {
  tours: number;
  entree: number;
  sortie: number;
  /** Relus depuis le cache : montrés, jamais comptés dans un budget. */
  cache: number;
  /** Des tours dont les jetons sont estimés. */
  estimes: number;
  /** En millionièmes de dollar. */
  cout: number;
  /** Des tours dont le coût n'est pas connu. */
  sansCout: number;
  dureeMs: number;
}

export interface Ligne extends Somme {
  projet: string;
  projetNom: string;
  agent: string;
  agentNom: string;
  harness: string;
  modele: string;
}

/** Ce qu'un niveau peut dépenser. */
export interface Budget {
  cents?: number;
  tokens?: number;
  minutes?: number;
  period: Periode;
}

export interface EtatBudget {
  /** `application`, `projet`, ou l'id d'un agent. */
  portee: string;
  budget: Budget;
  somme: Somme;
  atteint: boolean;
}

export interface Limite {
  id: string;
  nom: string | null;
  /** Le nom de la réserve dont elle fait partie. */
  reserve: string | null;
  utilise: number | null;
  renouvelle: string | null;
  fenetre: string | null;
  epuisee: boolean;
}

export interface Couts {
  lignes: Ligne[];
  projet: Somme;
  application: Somme;
  budgets: EtatBudget[];
  limites: { harness: string; le: string; limites: Limite[] }[];
}

export const PERIODES: { valeur: Periode; libelle: string; dit: string }[] = [
  { valeur: "day", libelle: tr("24 heures"), dit: tr("en 24 heures") },
  { valeur: "week", libelle: tr("7 jours"), dit: tr("en 7 jours") },
  { valeur: "month", libelle: tr("30 jours"), dit: tr("en 30 jours") },
  { valeur: "total", libelle: tr("depuis le début"), dit: tr("depuis le début") },
];

// ---- La carte ---------------------------------------------------------------

export function estEquipe(el: { manifeste?: unknown }): boolean {
  return (el.manifeste as { equipe?: unknown } | null | undefined)?.equipe === true;
}

/** La carte Équipe à montrer : celle du canevas affiché d'abord. */
export function carteEquipe(elements: Record<string, { canvas: string; manifeste?: unknown }>, canevas: string): string | null {
  const ids = Object.keys(elements).filter((id) => estEquipe(elements[id]));
  return ids.find((id) => elements[id].canvas === canevas) ?? ids[0] ?? null;
}

/** Les agents dans l'ordre de l'arbre : chaque sous-agent sous son auteur ;
 * celui dont l'auteur est parti se range à la fin, seul. */
export function rangs(agents: ProjectAgent[]): { agent: ProjectAgent; sous: boolean }[] {
  const la = (id: string) => agents.some((a) => a.id === id);
  const racines = agents.filter((a) => !a.spawnedBy);
  const orphelins = agents.filter((a) => a.spawnedBy && !la(a.spawnedBy));
  return [
    ...racines.flatMap((agent) => [
      { agent, sous: false },
      ...agents.filter((s) => s.spawnedBy === agent.id).map((s) => ({ agent: s, sous: true })),
    ]),
    ...orphelins.map((agent) => ({ agent, sous: false })),
  ];
}

// ---- Les mots ---------------------------------------------------------------

const ecrire = (n: number, decimales: number, min = decimales) =>
  n.toLocaleString(region(), { minimumFractionDigits: min, maximumFractionDigits: decimales });

/** Des millionièmes de dollar. */
export function dollars(millioniemes: number): string {
  if (millioniemes > 0 && millioniemes < 5_000) return tr("moins de 0,01 $");
  return tr("{montant} $", { montant: ecrire(millioniemes / 1_000_000, 2) });
}

export function jetons(n: number): string {
  if (n < 1000) return String(n);
  return n < 999_950 ? `${ecrire(n / 1000, 1, 0)} k` : `${ecrire(n / 1_000_000, 1, 0)} M`;
}

export function temps(ms: number): string {
  const minutes = Math.floor(ms / 60_000);
  if (minutes < 1) return `${Math.floor(ms / 1000)} s`;
  if (minutes < 60) return `${minutes} min`;
  const reste = minutes % 60;
  const heures = Math.floor(minutes / 60);
  return reste ? tr("{heures} h {minutes}", { heures, minutes: String(reste).padStart(2, "0") }) : tr("{heures} h", { heures });
}

/** Le coût d'une somme, sans cacher ce que le harness ne dit pas. */
export function coutDe(s: Somme): string {
  if (s.tours === 0) return tr("rien");
  if (s.sansCout === s.tours) return tr("coût inconnu");
  return s.sansCout > 0 ? tr("au moins {cout}", { cout: dollars(s.cout) }) : dollars(s.cout);
}

// ---- Les regroupements --------------------------------------------------------

export interface Groupe {
  cle: string;
  nom: string;
  somme: Somme;
}

const CHAMPS = ["tours", "entree", "sortie", "cache", "estimes", "cout", "sansCout", "dureeMs"] as const;

export const jetonsDe = (s: Somme): number => s.entree + s.sortie;

function regrouper(lignes: Ligne[], cle: (l: Ligne) => string, nom: (l: Ligne) => string): Groupe[] {
  const groupes = new Map<string, Groupe>();
  for (const l of lignes) {
    const deja = groupes.get(cle(l));
    const somme = Object.fromEntries(CHAMPS.map((c) => [c, l[c] + (deja?.somme[c] ?? 0)])) as unknown as Somme;
    groupes.set(cle(l), { cle: cle(l), nom: deja?.nom ?? nom(l), somme });
  }
  return [...groupes.values()].sort((a, b) => b.somme.cout - a.somme.cout || jetonsDe(b.somme) - jetonsDe(a.somme));
}

export const parAgent = (lignes: Ligne[]): Groupe[] =>
  regrouper(
    lignes,
    (l) => l.agent,
    (l) => l.agentNom,
  );

// Stryker disable next-line ArrowFunction,StringLiteral: un seul groupe, dont la clé et le nom ne se voient pas.
const ensemble = () => "";
/** Tous ces tours ensemble. */
export const total = (lignes: Ligne[]): Somme =>
  regrouper(lignes, ensemble, ensemble)[0]?.somme ?? { tours: 0, entree: 0, sortie: 0, cache: 0, estimes: 0, cout: 0, sansCout: 0, dureeMs: 0 };

export const parModele = (lignes: Ligne[], harness: (id: string) => string): Groupe[] =>
  regrouper(
    lignes,
    (l) => `${l.harness}/${l.modele}`,
    (l) => (l.modele ? `${l.modele} (${harness(l.harness)})` : harness(l.harness)),
  );

// ---- Les budgets --------------------------------------------------------------

type Plafond = "cents" | "tokens" | "minutes";

/** Ce qu'une somme prend de chaque plafond, dans son unité. */
const pris = (s: Somme): Record<Plafond, number> => ({ cents: s.cout / 10_000, tokens: jetonsDe(s), minutes: s.dureeMs / 60_000 });

/** La part utilisée du plafond le plus proche, en %, 100 au plus. */
export function partDuBudget(b: Budget, s: Somme): number {
  const p = pris(s);
  const parts = (["cents", "tokens", "minutes"] as const).map((c) => (b[c] ? (p[c] / b[c]) * 100 : 0));
  return Math.min(100, Math.max(...parts));
}

export function phraseBudget(b: Budget, s: Somme): string {
  const morceaux = [
    b.cents && tr("{cout} sur {max}", { cout: dollars(s.cout), max: dollars(b.cents * 10_000) }),
    b.tokens && tr("{pris} jetons sur {max}", { pris: jetons(jetonsDe(s)), max: jetons(b.tokens) }),
    b.minutes && tr("{temps} de travail sur {max}", { temps: temps(s.dureeMs), max: temps(b.minutes * 60_000) }),
  ].filter(Boolean);
  const periode = PERIODES.find((p) => p.valeur === b.period)!.dit;
  return morceaux.length > 1 || b.period === "total" ? `${morceaux.join(", ")}, ${periode}` : `${morceaux[0]} ${periode}`;
}

const MAX = 1e12;

/** Le budget avec ce plafond tel que l'humain vient de l'écrire (le coût en
 * dollars) ; `undefined` : plus aucun plafond ; `null` : illisible. */
export function lireBudget(b: Budget | undefined, plafond: Plafond, texte: string): Budget | undefined | null {
  const depart: Budget = b ?? { period: "month" };
  const { [plafond]: _, ...autres } = depart;
  const reste: Budget = autres;
  const propre = texte.replace(/\s/g, "").replace(",", ".");
  if (propre === "") return reste.cents || reste.tokens || reste.minutes ? reste : undefined;
  const n = Math.round(Number(propre) * (plafond === "cents" ? 100 : 1));
  return n >= 1 && n <= MAX ? { ...reste, [plafond]: n } : null;
}

// ---- Les abonnements ------------------------------------------------------------

/** Les réserves ordinaires d'un abonnement : inutile de les nommer. */
const ORDINAIRES = ["plan/", "codex/"];

export function nomLimite(l: Limite): string {
  const heures = /^PT(\d+)H$/.exec(String(l.fenetre))?.[1];
  const nom = heures ? tr("Fenêtre de {heures} h", { heures }) : l.fenetre === "P7D" ? tr("Semaine") : l.fenetre === "P1M" ? tr("Mois") : (l.nom ?? l.reserve ?? l.id);
  const precise = l.reserve && l.reserve !== nom && !ORDINAIRES.some((o) => l.id.startsWith(o));
  return precise ? `${nom} (${l.reserve})` : nom;
}

/** Quand une limite repart ; `null` : le harness ne le dit pas. */
export function quandRepart(iso: string | null, maintenant: number): string | null {
  const ms = Date.parse(String(iso)) - maintenant;
  if (Number.isNaN(ms)) return null;
  if (ms <= 0) return tr("renouvelée");
  const jours = Math.floor(ms / 86_400_000);
  const duree = jours >= 1 ? tr("{jours} j", { jours }) : temps(Math.ceil(ms / 60_000) * 60_000);
  return tr("repart dans {duree}", { duree });
}
