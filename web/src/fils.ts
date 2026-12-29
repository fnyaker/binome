// Les fils du projet (docs/fils.md) : leur ordre, leur état et leurs mots.

import { tr, trn } from "./langues/langue";
import { enCeMoment } from "./activite";
import { type Channel, type ChatMessage, type ChatState, FIL, type Mentionable, agentDe, filDe } from "./chat";

/** Le nom montré du fil principal. */
// Stryker disable next-line StringLiteral: un libellé, montré par les composants seulement.
export const PRINCIPAL = () => tr("Fil principal");

export interface FilRange {
  fil: Channel;
  /** Combien de fils ouverts au-dessus de lui. */
  rang: number;
}

export interface Rangement {
  /** Chacun sous celui d'où un agent l'a ouvert, dans l'ordre d'ouverture. */
  ouverts: FilRange[];
  /** Ceux qu'un agent a ouverts pour lui seul : flux, tournois. */
  autres: Channel[];
  /** Le dernier ouvert d'abord. */
  fermes: Channel[];
}

const aPart = (c: Channel) => !c.parent && c.members.includes(c.createdBy);

export function ranger(channels: Channel[]): Rangement {
  const vivants = channels.filter((c) => !c.closed);
  const la = vivants.filter((c) => !aPart(c));
  const enfants = (parent: string, rang: number): FilRange[] =>
    la.filter((c) => c.parent === parent).flatMap((fil) => [{ fil, rang }, ...enfants(fil.id, rang + 1)]);
  // D'un fil fermé, ou du principal : il se montre au premier rang.
  const racine = (c: Channel) => !la.some((x) => x.id === c.parent);
  return {
    ouverts: la.filter(racine).flatMap((fil) => [{ fil, rang: 0 }, ...enfants(fil.id, 1)]),
    autres: vivants.filter(aPart),
    fermes: channels.filter((c) => c.closed).reverse(),
  };
}

/** Ce qu'un fil a de particulier, du plus pressé au moins pressé. */
export type EtatFil = "accord" | "travaille" | "panne" | "repos";

export function etatDuFil(chat: Pick<ChatState, "agents" | "permissions">, fil: string): EtatFil {
  if (chat.permissions.some((p) => (p.thread ?? FIL) === fil)) return "accord";
  const etats = Object.keys(chat.agents)
    .filter((cle) => filDe(cle) === fil)
    .map((cle) => chat.agents[cle].state);
  if (etats.some((e) => e === "starting" || e === "thinking" || e === "waiting")) return "travaille";
  return etats.some((e) => e !== "idle") ? "panne" : "repos";
}

const ORDRE: EtatFil[] = ["accord", "travaille", "panne", "repos"];

/** L'état le plus pressé de ces fils. */
export const etatDes = (chat: Pick<ChatState, "agents" | "permissions">, fils: string[]): EtatFil =>
  ORDRE[Math.min(3, ...fils.map((f) => ORDRE.indexOf(etatDuFil(chat, f))))];

/** Ce qui s'y fait, en une ligne ; `null` au repos. */
export function quoiDansLeFil(agents: Mentionable[], chat: ChatState, fil: string): string | null {
  const l = enCeMoment(agents, chat, fil).filter((a) => a.actif);
  if (l.length === 0) return null;
  if (l.length > 1) return trn(l.length, "{n} agent au travail", "{n} agents au travail");
  return `${l[0].nom} : ${l[0].quoi}`;
}

/** Les agents qui travaillent dans ce fil : tous dans le principal. */
export function agentsDuFil<A extends Mentionable>(agents: A[], fil: Channel | undefined): A[] {
  return fil ? agents.filter((a) => fil.members.includes(a.id)) : agents;
}

/** Le nom d'un agent là où il travaille : « Assistant », « Assistant · Bras ». */
export function nomInstance(agents: Mentionable[], channels: Channel[], cle: string): string {
  const agent = agents.find((a) => a.id === agentDe(cle))?.name ?? tr("L'agent");
  const fil = channels.find((c) => c.id === filDe(cle))?.name;
  return fil ? `${agent} · ${fil}` : agent;
}

/** Les agents au travail, tous fils réunis. */
export const auTravail = (chat: Pick<ChatState, "agents">, fil?: string): string[] => [
  ...new Set(
    Object.keys(chat.agents)
      .filter((cle) => (fil === undefined || filDe(cle) === fil) && ["starting", "thinking", "waiting"].includes(chat.agents[cle].state))
      .map(agentDe),
  ),
];

/** Ceux de ces agents qui travaillent dans ce fil : on peut les corriger. */
export const occupesParmi = <A extends { id: string }>(agents: A[], chat: Pick<ChatState, "agents">, fil: string): A[] => {
  const ici = auTravail(chat, fil);
  return agents.filter((a) => ici.includes(a.id));
};

/** Le dernier message du fil est-il un plan à réaliser ? */
export const planPret = (messages: Pick<ChatMessage, "authorKind" | "status">[]): boolean => {
  const m = messages.at(-1);
  return m?.authorKind === "agent" && m.status === "done";
};

/** Les non-lus qui comptent sur la conversation repliée : ce qu'un agent dit
 * dans un fil qu'il a ouvert revient à celui d'où il l'a ouvert. */
export const nonLusEnTout = (channels: Channel[], nonLus: Record<string, number>): number =>
  Object.entries(nonLus)
    .filter(([id]) => !channels.some((c) => c.id === id && (c.parent || c.closed || aPart(c))))
    .reduce((n, [, x]) => n + x, 0);

/** Le fil que l'humain vient d'ouvrir : le premier de lui qu'on ne connaissait pas. */
export const nouveauDe = (channels: Channel[], connus: ReadonlySet<string>, moi: string): Channel | undefined =>
  channels.find((c) => c.createdBy === moi && !connus.has(c.id));
