// État et aides pures de la conversation avec les agents (voir docs/conversation.md).

import type { ChoixAvis } from "./apercu";
import { type Elements, estCadre, lecture, membres } from "./cadres";
import type { ApprovalKind, ProjectAgent } from "./api";
import { tr } from "./langues/langue";

export type AuthorKind = "human" | "agent" | "system";
export type MessageStatus = "streaming" | "done" | "cancelled" | "error";
export type ToolStatus = "pending" | "in_progress" | "completed" | "failed";
export type PlanStatus = "pending" | "in_progress" | "completed";

export interface PlanEntry {
  content: string;
  status: PlanStatus;
}

export type Activity =
  | {
      kind: "tool";
      id: string;
      title: string;
      status: ToolStatus;
      /** Catégorie ACP (`read`, `edit`, `execute`…). */
      category?: string;
      /** Ce qu'il a lu, changé ou affiché, raccourci par le moteur. */
      detail?: string;
      /** Où il commence dans le texte du message ; absent : au début. */
      at?: number;
      /** Les fichiers qu'il a cités ; absent : aucun (docs/code.md). */
      files?: string[];
    }
  | { kind: "plan"; id: "plan"; entries: PlanEntry[] };

/** Une image du projet, citée par un message (voir docs/captures.md). */
export interface ImageRef {
  id: string;
  name: string;
  mime: string;
  size: number;
}

export interface ChatMessage {
  id: string;
  channel: string;
  authorId: string;
  authorName: string;
  authorKind: AuthorKind;
  text: string;
  thought: string;
  /** Date RFC 3339. */
  at: string;
  status: MessageStatus;
  activities: Activity[];
  /** Éléments joints par « Demander à l'agent » (absent sur d'anciens messages). */
  context: ContextItem[];
  /** Images jointes ; absent : aucune. */
  images?: ImageRef[];
  /** Dit à voix haute : la transcription exacte (docs/conversation-vocale.md). */
  dictee?: string | null;
  /** Le fil où travaille l'agent qui l'a écrit ; absent : celui du message. */
  thread?: string;
}

/** Id du fil principal, toujours présent. */
// Stryker disable next-line StringLiteral: valeur utilisée seulement par l'interface (ChatPanel), non testée en unitaire.
export const FIL = "fil";

/** Ce qu'un fil change aux réglages de ses agents ; absent : comme ailleurs. */
export interface ReglagesDuFil {
  /** L'id d'un rôle. */
  role?: string;
  effort?: string;
  /** Une copie à relire, ou le dossier du fil. */
  copy?: boolean;
}

/** Un fil autre que le principal (docs/fils.md). */
export interface Channel {
  id: string;
  name: string;
  /** Ids d'agents. */
  members: string[];
  createdBy: string;
  at: string;
  /** Le fil d'où un agent l'a ouvert ; absent : ouvert par l'humain ou un flux. */
  parent?: string;
  settings?: ReglagesDuFil;
  /** Fini, rangé à part. Y écrire le rouvre. */
  closed?: boolean;
}

/** La clé d'un agent dans un fil : son id seul dans le principal. Miroir de
 * `Instance::cle` (crates/binome-server/src/chat/instance.rs). */
export const cleInstance = (agent: string, fil: string = FIL): string => (fil === FIL ? agent : `${agent}@${fil}`);

/** L'agent d'une clé d'instance. */
export const agentDe = (cle: string): string => cle.split("@")[0];

/** Le fil d'une clé d'instance. */
export const filDe = (cle: string): string => cle.split("@")[1] ?? FIL;

/** Un élément du projet, ou un passage de code (`src/a.rs:L10-24`), joint à un message. */
export interface ContextItem {
  id: string;
  kind: "note" | "canvas" | "document" | "code";
  title: string;
  text: string;
}

export type AgentState = "idle" | "starting" | "thinking" | "waiting" | "needsAuth" | "error";

export interface AgentStatus {
  state: AgentState;
  detail: string | null;
}

/** Pourquoi un agent est en pause : l'humain l'a dit (docs/pannes.md), un
 * budget est atteint, ou l'abonnement s'épuise (docs/couts.md). */
export type Pause = "human" | "budget" | "economy";

/** Le contexte d'une session d'agent, en jetons (voir docs/contexte.md). */
export interface AgentContext {
  used: number;
  /** Contexte max effectif ; inconnu : `null`. */
  max: number | null;
  /** Seuil de compactage automatique, en % (0 : jamais). */
  compactAt: number;
  /** `used` est une estimation (le harness n'annonce rien). */
  estimated: boolean;
}

/** Une commande annoncée par un harness (`available_commands_update`). */
export interface HarnessCommand {
  /** Sans la barre oblique. */
  name: string;
  description: string;
  hint: string | null;
}

export interface PermissionOption {
  optionId: string;
  name: string;
  kind: "allow_once" | "allow_always" | "reject_once" | "reject_always";
}

export interface Permission {
  requestId: string;
  agentId: string;
  /** Le fil où il travaille ; absent : le principal. */
  thread?: string;
  messageId: string;
  title: string;
  /** À lire avant de répondre : les fichiers et le message d'un commit… */
  detail?: string;
  options: PermissionOption[];
  /** Catégorie d'approbation ; absente : demande du harness. */
  kind?: ApprovalKind | "projectOptions" | "projectMethod" | "sharedMethod";
  /** Mode « la première fois » : un accord sera retenu pour l'agent. */
  remember?: boolean;
}

/** Messages du moteur vers les clients. */
export type ChatServerMsg =
  | {
      type: "history";
      messages: ChatMessage[];
      channels?: Channel[];
      agents: {
        agentId: string;
        thread?: string;
        state: AgentState;
        detail: string | null;
        context?: AgentContext | null;
        commands?: HarnessCommand[];
        images?: boolean | null;
        fallback?: string | null;
        pause?: Pause | null;
      }[];
      permissions: Permission[];
    }
  | { type: "message"; message: ChatMessage }
  | { type: "channel"; channel: Channel }
  | { type: "chunk"; messageId: string; kind: "text" | "thought"; text: string }
  | { type: "activity"; messageId: string; activity: Activity }
  | { type: "agents"; agents: ProjectAgent[] }
  | { type: "agentState"; agentId: string; thread?: string; state: AgentState; detail: string | null }
  | { type: "agentFallback"; agentId: string; thread?: string; model: string | null }
  | { type: "agentPause"; agentId: string; pause: Pause | null }
  | ({ type: "permission" } & Permission)
  | { type: "permissionDone"; requestId: string }
  | { type: "context"; agentId: string; thread?: string; context: AgentContext | null }
  | { type: "commands"; agentId: string; thread?: string; commands: HarnessCommand[] }
  | { type: "pending"; counts: Record<string, number> }
  | { type: "agentImages"; agentId: string; thread?: string; images: boolean | null }
  | { type: "captures"; captures: ImageRef[] };

/** Comment part un message : `corriger` interrompt ceux qui travaillent pour
 * qu'ils le lisent, `plan` demande un plan sans rien changer
 * (docs/conduire.md). */
export interface Facon {
  corriger?: boolean;
  plan?: boolean;
}

/** Messages du client vers le moteur. */
export type ChatClientMsg =
  | { type: "say"; channel: string; text: string; context?: ContextItem[]; images?: ImageRef[]; now?: true; plan?: true }
  | { type: "fork"; message: string }
  | { type: "openChannel"; members: string[]; name?: string; settings?: ReglagesDuFil }
  | { type: "closeChannel"; channel: string; closed: boolean }
  | { type: "stop"; agentId?: string; thread?: string }
  | { type: "permit"; requestId: string; optionId: string | null }
  | { type: "avis"; recette: string; choix: ChoixAvis; texte: string; images: ImageRef[]; variante: string | null; bug: boolean }
  | { type: "emergencyStop"; scope?: "project" | "app" }
  | { type: "notify"; agentId?: string; all?: boolean };

export interface ChatState {
  messages: ChatMessage[];
  channels: Channel[];
  /** Par clé d'instance (`cleInstance`), comme le contexte, les commandes, les
   * images et le modèle de secours. */
  agents: Record<string, AgentStatus>;
  permissions: Permission[];
  /** Contexte de chaque agent ; `null` : pas de session. */
  contexts: Record<string, AgentContext | null>;
  /** Commandes annoncées par le harness de chaque agent. */
  commands: Record<string, HarnessCommand[]>;
  /** Changements de l'humain en attente, par agent, depuis sa dernière notification. */
  pending: Record<string, number>;
  /** Chaque agent lit-il les images ? `null` : pas de session, on ne sait pas. */
  images: Record<string, boolean | null>;
  /** Le modèle de secours en service de chaque agent ; `null` : le sien. */
  fallbacks: Record<string, string | null>;
  pauses: Record<string, Pause | null>;
  /** Captures de `binome capture` en attente ; absent : on ne sait pas
   * (reconnexion), le moteur n'envoie la liste que si elle n'est pas vide. */
  captures?: ImageRef[];
  /** Dernière liste d'agents du projet reçue (un flux ajoute ou retire les siens). */
  roster?: ProjectAgent[];
  /** Vrai dès que l'historique est arrivé. */
  loaded: boolean;
}

export const emptyChat = (): ChatState => ({
  messages: [],
  channels: [],
  agents: {},
  permissions: [],
  contexts: {},
  commands: {},
  pending: {},
  images: {},
  fallbacks: {},
  pauses: {},
  loaded: false,
});

/** Applique un message du moteur : fonction pure, l'état reçu n'est pas modifié. */
export function applyChat(s: ChatState, m: ChatServerMsg): ChatState {
  const cle = (a: { agentId: string; thread?: string }) => cleInstance(a.agentId, a.thread);
  switch (m.type) {
    case "history":
      return {
        messages: m.messages,
        channels: m.channels ?? [],
        loaded: true,
        agents: Object.fromEntries(m.agents.map((a) => [cle(a), { state: a.state, detail: a.detail }])),
        permissions: m.permissions,
        contexts: Object.fromEntries(m.agents.map((a) => [cle(a), a.context ?? null])),
        commands: Object.fromEntries(m.agents.map((a) => [cle(a), a.commands ?? []])),
        pending: s.pending,
        images: Object.fromEntries(m.agents.map((a) => [cle(a), a.images ?? null])),
        fallbacks: Object.fromEntries(m.agents.map((a) => [cle(a), a.fallback ?? null])),
        pauses: Object.fromEntries(m.agents.map((a) => [a.agentId, a.pause ?? null])),
      };
    case "message":
      return { ...s, messages: upsert(s.messages, m.message, (x) => x.id) };
    case "channel":
      return { ...s, channels: upsert(s.channels, m.channel, (c) => c.id) };
    case "chunk":
      return patch(s, m.messageId, (x) =>
        m.kind === "text" ? { ...x, text: x.text + m.text } : { ...x, thought: x.thought + m.text },
      );
    case "activity":
      return patch(s, m.messageId, (x) => ({ ...x, activities: upsert(x.activities, m.activity, (a) => a.id) }));
    case "agents":
      return { ...s, roster: m.agents };
    case "agentState":
      return { ...s, agents: { ...s.agents, [cle(m)]: { state: m.state, detail: m.detail } } };
    case "agentFallback":
      return { ...s, fallbacks: { ...s.fallbacks, [cle(m)]: m.model } };
    case "agentPause":
      return { ...s, pauses: { ...s.pauses, [m.agentId]: m.pause } };
    case "permission": {
      const { type: _, ...p } = m;
      return { ...s, permissions: upsert(s.permissions, p, (x) => x.requestId) };
    }
    case "permissionDone":
      return { ...s, permissions: s.permissions.filter((p) => p.requestId !== m.requestId) };
    case "context":
      return { ...s, contexts: { ...s.contexts, [cle(m)]: m.context } };
    case "commands":
      return { ...s, commands: { ...s.commands, [cle(m)]: m.commands } };
    case "pending":
      return { ...s, pending: m.counts };
    case "agentImages":
      return { ...s, images: { ...s.images, [cle(m)]: m.images } };
    case "captures":
      return { ...s, captures: m.captures };
    default:
      // Un type que cette interface ne connaît pas (`code`…) : rien à changer ici.
      return s;
  }
}

/** Remplace l'élément de même clé, ou l'ajoute à la fin. */
function upsert<T>(list: T[], item: T, key: (x: T) => string): T[] {
  const k = key(item);
  const i = list.findIndex((x) => key(x) === k);
  return i < 0 ? [...list, item] : list.map((x, j) => (j === i ? item : x));
}

function patch(s: ChatState, id: string, f: (m: ChatMessage) => ChatMessage): ChatState {
  return { ...s, messages: s.messages.map((m) => (m.id === id ? f(m) : m)) };
}

/** Un participant que l'on peut mentionner. */
export interface Mentionable {
  id: string;
  name: string;
}

export interface Mention {
  start: number;
  end: number;
  /** `null` pour @tous. */
  agentId: string | null;
}

const WORD = /[\p{L}\p{N}_]/u;
const isWord = (c: string | undefined) => c !== undefined && WORD.test(c);

/** Noms mentionnables, le plus long d'abord (à longueur égale : ordre des agents, puis « tous »). */
function candidates(agents: Mentionable[]): { name: string; agentId: string | null }[] {
  const all = [...agents.map((a) => ({ name: a.name, agentId: a.id as string | null })), { name: "tous", agentId: null }];
  return all.filter((c) => c.name !== "").sort((a, b) => b.name.length - a.name.length);
}

/** Mentions `@Nom` d'un texte : insensible à la casse, nom le plus long d'abord. */
export function mentionsIn(text: string, agents: Mentionable[]): Mention[] {
  const names = candidates(agents);
  const lower = text.toLowerCase();
  const out: Mention[] = [];
  for (let i = lower.indexOf("@"); i >= 0; i = lower.indexOf("@", i + 1)) {
    if (isWord(text[i - 1])) continue;
    const hit = names.find((c) => lower.startsWith(c.name.toLowerCase(), i + 1) && !isWord(text[i + 1 + c.name.length]));
    if (hit) out.push({ start: i, end: i + 1 + hit.name.length, agentId: hit.agentId });
  }
  return out;
}

/** Qui recevra le message : les mentionnés, sinon l'agent par défaut (le premier). */
export function recipients(text: string, agents: Mentionable[]): Mentionable[] {
  const mentions = mentionsIn(text, agents);
  if (mentions.length === 0) return agents.slice(0, 1);
  if (mentions.some((m) => m.agentId === null)) return agents;
  return agents.filter((a) => mentions.some((m) => m.agentId === a.id));
}

export interface MentionCompletion {
  /** Position du `@`. */
  start: number;
  /** Position du curseur. */
  end: number;
  names: string[];
}

const MAX_MENTION = 40;

/** Propositions d'autocomplétion pour le `@` en cours de frappe avant le curseur. */
export function completeMention(text: string, caret: number, agents: Mentionable[]): MentionCompletion | null {
  const all = [...agents.map((a) => a.name), "tous"].filter((n) => n !== "");
  for (let i = caret - 1; i >= Math.max(0, caret - MAX_MENTION); i--) {
    if (text[i] !== "@" || (i > 0 && !/\s/.test(text[i - 1]))) continue;
    const typed = text.slice(i + 1, caret).toLowerCase();
    const names = all.filter((n) => n.toLowerCase().startsWith(typed));
    if (names.length > 0) return { start: i, end: caret, names };
  }
  return null;
}

/** Remplace la saisie en cours par `@nom ` et donne la nouvelle position du curseur. */
export function insertMention(text: string, c: MentionCompletion, name: string): { text: string; caret: number } {
  const before = text.slice(0, c.start) + "@" + name;
  const after = text.slice(c.end);
  if (after.startsWith(" ")) return { text: before + after, caret: before.length + 1 };
  return { text: before + " " + after, caret: before.length + 1 };
}

/** Une option de la demande refuse-t-elle déjà ? Sinon l'interface ajoute son bouton « Refuser ». */
export const hasRejectOption = (options: PermissionOption[]): boolean =>
  options.some((o) => o.kind === "reject_once" || o.kind === "reject_always");

const STATE_LABELS: Record<AgentState, string> = {
  idle: tr("prêt"),
  starting: tr("démarrage"),
  thinking: tr("réfléchit"),
  waiting: tr("attend ton accord"),
  needsAuth: tr("connexion requise"),
  error: tr("erreur"),
};

export const agentStateLabel = (s: AgentState): string => STATE_LABELS[s];

// ---- Fils ---------------------------------------------------------------

/** Messages d'un fil, dans l'ordre d'arrivée. */
export const channelMessages = (messages: ChatMessage[], channel: string): ChatMessage[] =>
  messages.filter((m) => m.channel === channel);

/**
 * Messages non lus par fil. `seen` donne, par fil, combien de messages l'onglet
 * a déjà montrés (tenu côté client) ; nos propres messages ne comptent jamais,
 * ni ceux qui s'écrivent encore.
 */
export function unreadCounts(messages: ChatMessage[], seen: Record<string, number>, selfId: string): Record<string, number> {
  const total: Record<string, number> = {};
  const unread: Record<string, number> = {};
  for (const m of messages) {
    const n = (total[m.channel] = (total[m.channel] ?? 0) + 1);
    unread[m.channel] ??= 0;
    const mine = m.authorKind === "human" && m.authorId === selfId;
    if (n > (seen[m.channel] ?? 0) && !mine && m.status !== "streaming") unread[m.channel]++;
  }
  return unread;
}

/** Combien de messages d'un fil sont lus quand on l'a sous les yeux : jusqu'au
 * premier qui s'écrit encore, qu'on n'aura lu qu'une fois fini. */
export function dejaLus(messages: ChatMessage[], channel: string): number {
  const l = channelMessages(messages, channel);
  const enCours = l.findIndex((m) => m.status === "streaming");
  return enCours < 0 ? l.length : enCours;
}

/** Nom par défaut d'un fil : les noms des membres, dans l'ordre donné, joints par « · ». */
export const defaultChannelName = (names: string[]): string => names.join(" · ");

/** Destinataires d'un message dans un fil autre que le principal : tous ceux qui
 * y travaillent (les mentions n'y changent rien). */
export function channelRecipients(channel: Channel, agents: Mentionable[]): Mentionable[] {
  return channel.members.flatMap((id) => agents.filter((a) => a.id === id));
}

// ---- Contexte joint -------------------------------------------------------

const MAX_CONTEXT = 4000;
const MAX_TITLE = 40;
const MAX_PREVIEW = 200;

const clip = (text: string, max: number) => text.slice(0, max);

/** Ce que `contextFromSelection` lit du projet. */
export interface ContextSource {
  elements: Elements;
  canvases: Record<string, { name: string }>;
  documents: Record<string, { title: string; body: string }>;
}

/** Fabrique les éléments de contexte des éléments (ou documents) sélectionnés ; inconnus ignorés. */
export function contextFromSelection(p: ContextSource, ids: string[]): ContextItem[] {
  const out: ContextItem[] = [];
  for (const id of ids) {
    const el = p.elements[id];
    const doc = p.documents[id];
    if (el && estCadre(el)) {
      const dedans = lecture(p.elements, membres(p.elements, id)).map((m) => p.elements[m].text.trim());
      const title = clip(el.text.trim().split("\n")[0].trim(), MAX_TITLE) || tr("Cadre sans titre");
      out.push({ id, kind: "note", title, text: clip([title, ...dedans.filter(Boolean)].join("\n"), MAX_CONTEXT) });
    } else if (el && el.kind === "portal") {
      const target = el.target ? p.canvases[el.target] : undefined;
      const text = el.target
        ? Object.values(p.elements)
            .filter((e) => e.canvas === el.target && e.text !== "")
            .map((e) => e.text)
            .join("\n")
        : "";
      out.push({ id, kind: "canvas", title: target?.name ?? el.text, text: clip(text, MAX_CONTEXT) });
    } else if (el) {
      const title = clip(el.text.split("\n")[0], MAX_TITLE);
      out.push({ id, kind: "note", title: title || tr("Note vide"), text: clip(el.text, MAX_CONTEXT) });
    } else if (doc) {
      out.push({ id, kind: "document", title: doc.title || tr("Sans titre"), text: clip(doc.body, MAX_CONTEXT) });
    }
  }
  return out;
}

/** Début du texte d'un élément de contexte, pour l'infobulle. */
export const contextPreview = (text: string): string =>
  text.length > MAX_PREVIEW ? clip(text, MAX_PREVIEW) + "…" : text;
