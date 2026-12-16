// Accès au moteur local : jeton de session, identité de l'acteur, API HTTP.

const TOKEN_KEY = "binome.token";

/** Le jeton arrive dans l'URL ouverte par le moteur (`#token=…`), puis reste
 * en mémoire de session pour ne pas traîner dans l'historique. */
export function sessionToken(): string {
  const m = location.hash.match(/token=([A-Za-z0-9_-]+)/);
  if (m) {
    sessionStorage.setItem(TOKEN_KEY, m[1]);
    // Stryker disable next-line StringLiteral: le titre est ignoré par les navigateurs.
    history.replaceState(null, "", location.pathname + location.search);
  }
  return sessionStorage.getItem(TOKEN_KEY) ?? import.meta.env.VITE_BINOME_TOKEN ?? "";
}

export interface Actor {
  id: string;
  name: string;
  kind: "human" | "agent" | "system";
}

/** Chaque onglet est un acteur distinct ; le nom est partagé entre onglets. */
export function localActor(): Actor {
  let id = sessionStorage.getItem("binome.actorId");
  if (!id) {
    id = "h-" + crypto.randomUUID().slice(0, 8);
    sessionStorage.setItem("binome.actorId", id);
  }
  return { id, name: localStorage.getItem("binome.name") || "Humain", kind: "human" };
}

export function setLocalName(name: string) {
  localStorage.setItem("binome.name", name.trim() || "Humain");
}

export interface ProjectInfo {
  id: string;
  name: string;
  createdAt: string;
  updatedAt: string;
}

export interface JournalEntry {
  seq: number;
  at: string;
  actorId: string;
  actorName: string;
  actorKind: string;
  summary: string;
  size: number;
}

export interface Handshake {
  protocolVersion: number;
  agentName: string | null;
  agentVersion: string | null;
  authMethods: string[];
  capabilities: unknown;
}

export type AgentStatus =
  | { state: "detected" }
  | { state: "connecting" }
  | { state: "ready"; handshake: Handshake }
  | { state: "failed"; message: string };

export interface DetectedAgent {
  id: string;
  name: string;
  vendor: string;
  path: string;
  version: string | null;
  acp: { program: string; args: string[] } | null;
  status: AgentStatus;
}

export interface LocalServer {
  id: string;
  name: string;
  baseUrl: string;
  models: string[];
  hasKey: boolean;
}

export interface Discovery {
  agents: DetectedAgent[];
  localServers: LocalServer[];
  scanning: boolean;
}

async function call<T>(path: string, init: RequestInit = {}): Promise<T> {
  const res = await fetch(path, {
    ...init,
    headers: {
      "content-type": "application/json",
      "x-binome-token": sessionToken(),
    },
  });
  if (!res.ok) throw new Error(`${res.status} ${await res.text()}`);
  if (res.status === 202 || res.status === 204) return undefined as T;
  return res.json() as Promise<T>;
}

export const api = {
  listProjects: () => call<ProjectInfo[]>("/api/projects"),
  createProject: (name: string) =>
    call<ProjectInfo>("/api/projects", { method: "POST", body: JSON.stringify({ name }) }),
  journal: (id: string, limit = 50) =>
    call<JournalEntry[]>(`/api/projects/${id}/journal?limit=${limit}`),
  agents: () => call<Discovery>("/api/agents"),
  scanAgents: () => call<void>("/api/agents/scan", { method: "POST" }),
  connectAgent: (id: string) => call<AgentStatus>(`/api/agents/${id}/connect`, { method: "POST" }),
};

export function wsUrl(projectId: string, loc: Pick<Location, "protocol" | "host"> = location): string {
  const proto = loc.protocol === "https:" ? "wss" : "ws";
  return `${proto}://${loc.host}/ws/projects/${projectId}?token=${sessionToken()}`;
}

/** Couleur stable dérivée d'un identifiant d'acteur. */
export function actorColor(id: string): string {
  let h = 0;
  for (const c of id) h = (h * 31 + c.charCodeAt(0)) % 360;
  return `hsl(${h} 65% 45%)`;
}
