// État et aides pures de la conversation avec les agents (voir docs/conversation.md).

export type AuthorKind = "human" | "agent" | "system";
export type MessageStatus = "streaming" | "done" | "cancelled" | "error";
export type ToolStatus = "pending" | "in_progress" | "completed" | "failed";
export type PlanStatus = "pending" | "in_progress" | "completed";

export interface PlanEntry {
  content: string;
  status: PlanStatus;
}

export type Activity =
  | { kind: "tool"; id: string; title: string; status: ToolStatus }
  | { kind: "plan"; id: "plan"; entries: PlanEntry[] };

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
}

export type AgentState = "idle" | "starting" | "thinking" | "waiting" | "needsAuth" | "error";

export interface AgentStatus {
  state: AgentState;
  detail: string | null;
}

export interface PermissionOption {
  optionId: string;
  name: string;
  kind: "allow_once" | "allow_always" | "reject_once" | "reject_always";
}

export interface Permission {
  requestId: string;
  agentId: string;
  messageId: string;
  title: string;
  options: PermissionOption[];
}

/** Messages du moteur vers les clients. */
export type ChatServerMsg =
  | {
      type: "history";
      messages: ChatMessage[];
      agents: { agentId: string; state: AgentState; detail: string | null }[];
      permissions: Permission[];
    }
  | { type: "message"; message: ChatMessage }
  | { type: "chunk"; messageId: string; kind: "text" | "thought"; text: string }
  | { type: "activity"; messageId: string; activity: Activity }
  | { type: "agentState"; agentId: string; state: AgentState; detail: string | null }
  | ({ type: "permission" } & Permission)
  | { type: "permissionDone"; requestId: string };

/** Messages du client vers le moteur. */
export type ChatClientMsg =
  | { type: "say"; channel: "fil"; text: string }
  | { type: "stop"; agentId?: string }
  | { type: "permit"; requestId: string; optionId: string | null };

export interface ChatState {
  messages: ChatMessage[];
  agents: Record<string, AgentStatus>;
  permissions: Permission[];
}

export const emptyChat = (): ChatState => ({ messages: [], agents: {}, permissions: [] });

/** Applique un message du moteur : fonction pure, l'état reçu n'est pas modifié. */
export function applyChat(s: ChatState, m: ChatServerMsg): ChatState {
  switch (m.type) {
    case "history":
      return {
        messages: m.messages,
        agents: Object.fromEntries(m.agents.map((a) => [a.agentId, { state: a.state, detail: a.detail }])),
        permissions: m.permissions,
      };
    case "message":
      return { ...s, messages: upsert(s.messages, m.message, (x) => x.id) };
    case "chunk":
      return patch(s, m.messageId, (x) =>
        m.kind === "text" ? { ...x, text: x.text + m.text } : { ...x, thought: x.thought + m.text },
      );
    case "activity":
      return patch(s, m.messageId, (x) => ({ ...x, activities: upsert(x.activities, m.activity, (a) => a.id) }));
    case "agentState":
      return { ...s, agents: { ...s.agents, [m.agentId]: { state: m.state, detail: m.detail } } };
    case "permission": {
      const { type: _, ...p } = m;
      return { ...s, permissions: upsert(s.permissions, p, (x) => x.requestId) };
    }
    case "permissionDone":
      return { ...s, permissions: s.permissions.filter((p) => p.requestId !== m.requestId) };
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
  idle: "prêt",
  starting: "démarrage",
  thinking: "réfléchit",
  waiting: "attend ton accord",
  needsAuth: "connexion requise",
  error: "erreur",
};

export const agentStateLabel = (s: AgentState): string => STATE_LABELS[s];
