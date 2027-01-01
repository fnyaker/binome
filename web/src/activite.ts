// Suivre les agents : ce qu'un message raconte, étape par étape, et ce que
// chaque agent fait en ce moment (voir docs/conversation.md).

import {
  type Activity,
  type AgentState,
  type Channel,
  type ChatMessage,
  type ChatState,
  FIL,
  type Mentionable,
  type Pause,
  type PlanEntry,
  agentDe,
  agentStateLabel,
  channelRecipients,
  cleInstance,
  filDe,
  recipients,
} from "./chat";
import { tr } from "./langues/langue";

export type Outil = Extract<Activity, { kind: "tool" }>;

/** Un morceau du message : du texte, ou les outils utilisés à cet endroit. */
export type Etape = { t: "texte"; texte: string } | { t: "outils"; outils: Outil[] };

const estOutil = (a: Activity): a is Outil => a.kind === "tool";

/** Le message dans l'ordre où il s'est écrit : texte, outils, texte… */
export function etapes(m: Pick<ChatMessage, "text" | "activities">): Etape[] {
  const out: Etape[] = [];
  let ici = 0;
  const texte = (fin: number) => {
    const morceau = m.text.slice(ici, fin).trim();
    if (morceau) out.push({ t: "texte", texte: morceau });
    ici = fin;
  };
  for (const o of m.activities.filter(estOutil).sort((a, b) => (a.at ?? 0) - (b.at ?? 0))) {
    texte(o.at ?? 0);
    const dernier = out.at(-1);
    if (dernier?.t === "outils") dernier.outils.push(o);
    else out.push({ t: "outils", outils: [o] });
  }
  texte(m.text.length);
  return out;
}

export const texteDe = (e: Etape): string | false => e.t === "texte" && e.texte;
export const outilsDe = (e: Etape): Outil[] | false => e.t === "outils" && e.outils;

/** Un tour fini sans un mot : sans le dire, sa bulle est vide. */
export const muet = (m: Pick<ChatMessage, "text" | "status" | "authorKind" | "images">): boolean =>
  m.authorKind === "agent" && m.status === "done" && !m.text.trim() && !m.images?.length;

/** Le plan d'un message, s'il en a un. */
export const planDe = (m: Pick<ChatMessage, "activities">): PlanEntry[] =>
  m.activities.flatMap((a) => (a.kind === "plan" ? a.entries : []));

/** « Étape 2 sur 5 : Écrire les tests », ou rien sans étape en cours. */
export function etapeDuPlan(m: Pick<ChatMessage, "activities">): string | null {
  const plan = planDe(m);
  const i = plan.findIndex((e) => e.status === "in_progress");
  return i < 0 ? null : tr("Étape {valeur} sur {length} : {content}", { valeur: i + 1, length: plan.length, content: plan[i].content });
}

/** L'outil en cours d'un message, le dernier s'il y en a plusieurs. */
export const outilEnCours = (m: Pick<ChatMessage, "activities">): Outil | undefined =>
  // Stryker disable next-line MethodExpression: un plan n'a pas d'état, le filtre ne sert qu'au type
  m.activities.filter(estOutil).findLast((o) => o.status === "in_progress" || o.status === "pending");

/** Ce que l'agent fait à cet instant, d'après son message en cours. */
export function faitMaintenant(m: Pick<ChatMessage, "text" | "activities">): string {
  const actif = outilEnCours(m);
  if (actif) return actif.title;
  const derniere = etapes(m).at(-1);
  return derniere?.t === "texte" ? tr("Écrit") : tr("Réfléchit");
}

const PENSEE_MAX = 240;

/** La fin de la réflexion, pour la suivre pendant qu'elle s'écrit. */
export function finDePensee(thought: string): string {
  const texte = thought.trim();
  if (texte.length <= PENSEE_MAX) return texte;
  const fin = texte.slice(-PENSEE_MAX);
  // On commence à un mot entier.
  return "…" + fin.slice(fin.search(/\s/) + 1);
}

/** « 42 s », « 3 min 05 s », « 1 h 02 min ». */
export function duree(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const deux = (n: number) => String(n).padStart(2, "0");
  if (s < 60) return `${s} s`;
  if (s < 3600) return `${Math.floor(s / 60)} min ${deux(s % 60)} s`;
  return `${Math.floor(s / 3600)} h ${deux(Math.floor(s / 60) % 60)} min`;
}

/** L'état d'un outil, en mots ; un outil réussi n'a rien à dire. */
export function etatOutil(o: Outil, fini: boolean): string | null {
  if (o.status === "failed") return tr("échec");
  if (o.status === "completed") return null;
  return fini ? tr("arrêté") : tr("en cours");
}

/** Une ligne d'un changement de fichier : ajoutée, retirée, ou autre. */
export function sorteDeLigne(o: Pick<Outil, "category">, ligne: string): "ajout" | "retrait" | null {
  if (o.category !== "edit") return null;
  return ligne.startsWith("+ ") ? "ajout" : ligne.startsWith("- ") ? "retrait" : null;
}

/** Un agent, et ce qu'il fait. */
export interface EnActivite {
  id: string;
  nom: string;
  etat: AgentState;
  /** Travaille-t-il, ou demande-t-il l'attention de l'humain ? */
  actif: boolean;
  quoi: string;
  /** L'étape de son plan. */
  plan: string | null;
  /** Date de début du tour. */
  depuis: string | null;
  /** Où il travaille : l'id et le nom du fil. */
  canal: { id: string; nom: string } | null;
  /** Les autres fils où il n'est pas au repos. */
  ailleurs: { id: string; nom: string }[];
  /** Messages de l'humain qu'il lira à la fin de ce tour. */
  attente: number;
  /** En pause, ou il s'y met à la fin de ce tour. */
  pause: boolean;
  /** Le modèle de secours sur lequel il tourne. */
  secours: string | null;
}

/** Ce que devient un message de l'humain : l'agent s'y met, ou le lira. */
export function suiteDuMessage(a: EnActivite | undefined): string | null {
  if (!a?.actif) return null;
  return a.attente > 0 ? tr("{nom} le lira à la fin de ce tour.", { nom: a.nom }) : `${a.nom} : ${a.quoi}`;
}

const EN_PAUSE: Record<Pause, string> = { human: tr("en pause"), budget: tr("budget atteint"), economy: tr("en mode économie") };

/** Ce qu'une pause change pour l'humain. */
export function phrasePause(p: Pause, auTravail: boolean): string {
  if (p === "economy") return tr("Mode économie : il te répond, mais les autres agents attendent.");
  if (p === "budget")
    return auTravail
      ? tr("Budget atteint : il s'arrête à la fin de ce tour.")
      : tr("Budget atteint : tes messages l'attendent. Reprendre remet le compteur à zéro.");
  return auTravail ? tr("En pause à la fin de ce tour.") : tr("En pause : tes messages l'attendent.");
}

/** Du plus pressé au moins pressé : ce qui se montre d'un agent dans plusieurs fils. */
// Stryker disable next-line StringLiteral: absent de la liste, « waiting » passe quand même en tête (-1).
const PRESSE: AgentState[] = ["waiting", "thinking", "starting", "needsAuth", "error"];

const nomDuFil = (channels: Channel[], id: string) => channels.find((c) => c.id === id)?.name ?? FIL;

/** Les fils où cet agent n'est pas au repos, le plus pressé d'abord. */
const filsActifs = (chat: Pick<ChatState, "agents">, agent: string): string[] =>
  Object.keys(chat.agents)
    .filter((cle) => agentDe(cle) === agent && chat.agents[cle].state !== "idle")
    .sort((a, b) => PRESSE.indexOf(chat.agents[a].state) - PRESSE.indexOf(chat.agents[b].state))
    .map(filDe);

/** Ce que fait chaque agent, dans l'ordre donné : dans `fil`, ou, sans lui, là
 * où c'est le plus pressé. */
export function enCeMoment(
  agents: Mentionable[],
  chat: Pick<ChatState, "agents" | "messages" | "channels"> & Partial<Pick<ChatState, "pauses" | "fallbacks">>,
  fil?: string,
): EnActivite[] {
  return agents.map((a) => {
    const partout = filsActifs(chat, a.id);
    const ici = fil ?? partout[0] ?? FIL;
    const cle = cleInstance(a.id, ici);
    const { state: etat, detail } = chat.agents[cle] ?? { state: "idle" as const, detail: null };
    const i = chat.messages.findLastIndex((m) => m.authorId === a.id && (m.thread ?? m.channel) === ici && m.status === "streaming");
    const m = etat === "idle" ? undefined : chat.messages[i];
    const prive = chat.channels.find((c) => c.id === ici);
    const recoit = (x: ChatMessage) =>
      x.channel === ici && (prive ? channelRecipients(prive, agents) : recipients(x.text, agents)).some((d) => d.id === a.id);
    const raison = chat.pauses?.[a.id];
    const pause = !!raison;
    const repos = raison && etat === "idle" ? EN_PAUSE[raison] : agentStateLabel(etat);
    return {
      id: a.id,
      nom: a.name,
      etat,
      actif: etat !== "idle",
      quoi: detail ?? (etat === "thinking" && m ? faitMaintenant(m) : repos),
      plan: m ? etapeDuPlan(m) : null,
      depuis: m?.at ?? null,
      canal: m ? { id: ici, nom: nomDuFil(chat.channels, ici) } : null,
      ailleurs: partout.filter((f) => f !== ici).map((f) => ({ id: f, nom: nomDuFil(chat.channels, f) })),
      attente: m ? chat.messages.slice(i + 1).filter((x) => x.authorKind === "human" && recoit(x)).length : 0,
      pause,
      secours: chat.fallbacks?.[cle] ?? null,
    };
  });
}
