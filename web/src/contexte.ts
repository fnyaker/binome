// Contexte des agents : jauge, commandes du fil et réglages (contexte max,
// seuil de compactage). Miroir de `binome_store::contexte` et de
// `chat::contexte` côté moteur (voir docs/contexte.md).

import type { Handoff, ModelContext, Overrides, Settings } from "./api";
import type { AgentContext, AgentState, HarnessCommand } from "./chat";
import { type Fiche, declencheursDe, entreeDe, identifiant } from "./flux/modele";
import { type Niveau, herite } from "./heritage";
import { region, tr } from "./langues/langue";

/** Seuil de compactage par défaut, en %. */
export const COMPACTER_A = 80;

// Les jetons sont des entiers : pas de décimales à régler.
const FORMAT = new Intl.NumberFormat(region());

/** Un nombre de jetons, groupé par milliers. */
export const jetons = (n: number): string => FORMAT.format(n);

/** Ce que montre la jauge d'un agent. */
export interface Jauge {
  /** Utilisé / max, « ≈ » devant une estimation. */
  texte: string;
  /** Part remplie, de 0 à 1. */
  part: number;
  /** Position du seuil, de 0 à 1 ; aucun : pas de compactage automatique. */
  seuil: number | null;
  /** Le seuil est atteint : la barre prend l'accent. */
  depasse: boolean;
  estimation: boolean;
  /** L'infobulle. */
  titre: string;
}

/** Ce que dit la jauge sans mesure : au premier tour, l'agent travaille déjà
 * et ses chiffres viennent avec sa réponse. */
export const sansMesure = (etat: AgentState | undefined): string =>
  etat === "starting" || etat === "thinking" || etat === "waiting" ? tr("premier tour…") : tr("pas de session");

/** La jauge d'un contexte ; aucune session : rien. */
export function jauge(c: AgentContext | null | undefined): Jauge | null {
  if (!c) return null;
  // Un contexte max nul vaut inconnu : pas de division par zéro.
  const max = c.max || null;
  const actif = max !== null && c.compactAt > 0;
  const pct = max === null ? null : Math.floor((c.used * 100) / max);
  const mesure = [pct === null ? null : tr("{pourcent} %", { pourcent: pct }), c.estimated ? tr("estimation") : null].filter(Boolean).join(", ");
  const total = max === null ? "" : ` / ${jetons(max)}`;
  const quantite = c.estimated ? tr("environ {jetons}", { jetons: `${jetons(c.used)}${total}` }) : `${jetons(c.used)}${total}`;
  const suite =
    max === null ? tr("contexte max inconnu") : actif ? tr("compactage automatique à {seuil} %", { seuil: c.compactAt }) : tr("pas de compactage automatique");
  return {
    texte: `${c.estimated ? "≈ " : ""}${jetons(c.used)}${total}`,
    part: max === null ? 0 : Math.min(1, c.used / max),
    seuil: actif ? c.compactAt / 100 : null,
    depasse: actif && c.used * 100 >= max * c.compactAt,
    estimation: c.estimated,
    titre: mesure
      ? tr("Contexte : {quantite} jetons ({mesure}), {suite}", { quantite, mesure, suite })
      : tr("Contexte : {quantite} jetons, {suite}", { quantite, suite }),
  };
}

/** Les commandes de Binome, toujours proposées en premier. */
export const COMMANDES_BINOME: HarnessCommand[] = [
  { name: "compacter", description: tr("Compacter le contexte, avec un résumé de passation"), hint: null },
  { name: "vider", description: tr("Session neuve, sans résumé"), hint: null },
  { name: "contexte", description: tr("Détail du contexte"), hint: null },
  { name: "arreter", description: tr("Arrêter le tour en cours"), hint: null },
];

export interface CommandCompletion {
  /** Position du `/`. */
  start: number;
  /** Position du curseur. */
  end: number;
  items: HarnessCommand[];
}

/** Propositions pour la commande en cours de frappe : un `/` en début de
 * message (après d'éventuelles mentions), le curseur dans son nom. */
export function completeCommand(text: string, caret: number, harness: HarnessCommand[]): CommandCompletion | null {
  const avant = text.slice(0, caret);
  const m = /^((?:@\S+\s+)*)\/([\p{L}\p{N}_:-]*)$/u.exec(avant);
  if (!m) return null;
  const tape = m[2].toLowerCase();
  const items: HarnessCommand[] = [];
  for (const c of [...COMMANDES_BINOME, ...harness]) {
    if (c.name.toLowerCase().startsWith(tape) && !items.some((i) => i.name === c.name)) items.push(c);
  }
  return items.length === 0 ? null : { start: m[1].length, end: caret, items };
}

/** Remplace la saisie par `/nom ` et donne la nouvelle position du curseur. */
export function insertCommand(text: string, c: CommandCompletion, name: string): { text: string; caret: number } {
  const before = text.slice(0, c.start) + "/" + name;
  const after = text.slice(c.end);
  if (after.startsWith(" ")) return { text: before + after, caret: before.length + 1 };
  return { text: before + " " + after, caret: before.length + 1 };
}

/** Les flux qui se lancent par `/nom` (docs/flux.md). */
export function commandesFlux(flux: Fiche[]): HarnessCommand[] {
  return flux
    .filter((f) => f.actif && declencheursDe(f).some((d) => d.genre === "commande"))
    .map((f) => ({ name: identifiant(f.nom), description: f.description || f.nom, hint: entreeDe(f)[0]?.nom ?? null }));
}

/** Les commandes annoncées par les harness des agents `ids`, sans doublon. */
export function commandesDe(commands: Record<string, HarnessCommand[]>, ids: string[]): HarnessCommand[] {
  const out: HarnessCommand[] = [];
  for (const id of ids) for (const c of commands[id] ?? []) if (!out.some((o) => o.name === c.name)) out.push(c);
  return out;
}

/** Le contexte réglé pour un modèle d'un harness, au niveau de l'application. */
export function contexteModele(s: Settings, harness: string, model: string | null): ModelContext {
  return (model && s.harnesses[harness]?.models?.[model]) || {};
}

/** Les réglages avec le contexte d'un modèle changé ; `null` : le défaut. */
export function avecContexteModele(s: Settings, harness: string, model: string, change: ModelContext): Settings {
  const prefs = s.harnesses[harness] ?? { enabled: true, model: null, effort: null };
  const merged: Record<string, number | null | undefined> = { ...prefs.models?.[model], ...change };
  const entry = Object.fromEntries(Object.entries(merged).filter(([, v]) => v != null)) as ModelContext;
  const { [model]: _, ...others } = prefs.models ?? {};
  const models = Object.keys(entry).length === 0 ? others : { ...others, [model]: entry };
  return { ...s, harnesses: { ...s.harnesses, [harness]: { ...prefs, models } } };
}

/** Le contexte effectif d'un agent (ou du projet, `agent` nul) qui tourne
 * avec `model`, et d'où vient chaque valeur. */
export function contexteHerite(
  s: Settings,
  projet: Overrides,
  agent: Overrides | null,
  harness: string,
  model: string | null,
): { max: number | null; compactAt: number; sourceMax: Niveau; sourceSeuil: Niveau } {
  const app = contexteModele(s, harness, model);
  const max = herite<number | null>(app.contextMax ?? null, projet.contextMax, agent?.contextMax);
  const seuil = herite(app.compactAt ?? COMPACTER_A, projet.compactAt, agent?.compactAt);
  return { max: max.valeur, compactAt: seuil.valeur, sourceMax: max.source, sourceSeuil: seuil.source };
}

const BORNES = {
  contextMax: (n: number) => n >= 1000 && n <= 100_000_000,
  compactAt: (n: number) => n === 0 || (n >= 10 && n <= 100),
};

/** Un nombre saisi : vide, `null` (hériter) ; hors bornes ou illisible,
 * `undefined` (rien à enregistrer). */
export function lireNombre(texte: string, cle: keyof typeof BORNES): number | null | undefined {
  if (texte.trim() === "") return null;
  const n = Number(texte);
  return Number.isInteger(n) && BORNES[cle](n) ? n : undefined;
}

const RAISONS = { threshold: tr("seuil atteint"), command: tr("à ta demande"), harness: tr("compacté seul par le harness"), snapshot: tr("instantané") };
const VOIES = { harness: tr("/compact du harness"), session: tr("session neuve") };

/** Une ligne qui décrit un résumé de passation. */
export function libelleHandoff(h: Pick<Handoff, "reason" | "way" | "used" | "max">): string {
  const parts = [RAISONS[h.reason]];
  if (h.reason !== "harness" && h.reason !== "snapshot") parts.push(VOIES[h.way]);
  parts.push(tr("{quantite} jetons", { quantite: `${jetons(h.used)}${h.max === null ? "" : ` / ${jetons(h.max)}`}` }));
  return parts.join(" · ");
}
