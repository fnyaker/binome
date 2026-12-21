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

export type WriteMode = "direct" | "suggestion";
/** Thème : Encre (sombre), Papier (clair) ou celui du système. */
export type Theme = "system" | "encre" | "papier";

/** Les catégories d'actions d'agent qui demandent l'accord de l'humain
 * (voir `docs/securite.md`). */
export type ApprovalKind = "permission" | "delete" | "push" | "network" | "flow";
/** Demander à chaque fois, la première fois, ou jamais. */
export type ApprovalMode = "ask" | "first" | "auto";
/** Limite d'une ressource d'un conteneur : défaut prudent, aucune, ou une
 * valeur (cœurs pour `cpus`, Mo pour `memory`). */
export type Limit = "auto" | "none" | number;

/** Ce qu'un projet ou un agent remplace ; absent (ou `null`) : hérité. */
export interface Overrides {
  writeMode?: WriteMode | null;
  containers?: ContainerPref | null;
  /** Projet seulement. */
  relayLimit?: number | null;
  subagentLimit?: number | null;
  cpus?: Limit | null;
  memory?: Limit | null;
  /** Une catégorie absente hérite. */
  approvals?: Partial<Record<ApprovalKind, ApprovalMode>>;
}

/** Un agent : participant IA du projet, fourni par un harness. */
export interface ProjectAgent extends Overrides {
  id: string;
  name: string;
  /** Identifiant du harness qui le fait tourner (`opencode`, `claude`…). */
  harness: string;
  model: string | null;
  effort: string | null;
  /** Peut servir de modèle à des sous-agents créés par les autres agents. */
  duplicable?: boolean;
  /** Identifiant de l'agent créateur, pour un sous-agent. */
  spawnedBy?: string | null;
  /** Identifiant de l'agent dupliquable dont il est la copie. */
  basedOn?: string | null;
  /** Les dossiers supplémentaires qu'il voit : absent ou `null`, tous ;
   * sinon leurs noms. */
  folders?: string[] | null;
}

/** Un dossier du PC partagé avec les agents (voir `docs/dossiers.md`). */
export interface ExtraFolder {
  /** Chemin absolu, normalisé par le moteur. */
  path: string;
  /** Nom unique : le dossier est monté sur `/dossiers/<nom>`. */
  name: string;
  /** Lecture et écriture ; sinon, lecture seule. */
  write: boolean;
}

/** Ce que montre le sélecteur de dossier (`GET /api/folders`). */
export interface FolderListing {
  path: string;
  /** `null` au dossier personnel : on ne remonte pas plus haut. */
  parent: string | null;
  entries: { name: string; path: string; refused: string | null }[];
}

export interface ProjectInfo extends Overrides {
  id: string;
  name: string;
  createdAt: string;
  updatedAt: string;
  agents: ProjectAgent[];
  /** Archivé : les agents sont arrêtés et ne se réveillent plus. */
  archived?: boolean;
  /** Accent propre au projet (`#rrggbb`) ; absent : celui des réglages. */
  accent?: string | null;
  /** Dossiers propres au projet, en plus de ceux des réglages. */
  extraFolders?: ExtraFolder[];
  /** Dossier de travail choisi ; absent : `espace-agents`. */
  workdir?: string | null;
}

/** Ce que les réglages du projet envoient au moteur : les réglages remplacés
 * sont à plat, à côté des autres champs. */
export interface ProjectSettingsBody extends Overrides {
  agents: ProjectAgent[];
  accent: string | null;
  extraFolders: ExtraFolder[];
  workdir: string | null;
  archived: boolean;
}

/** Préférences d'un harness : actif, modèle et effort par défaut. */
export interface HarnessPrefs {
  enabled: boolean;
  model: string | null;
  effort: string | null;
}

/** Où tournent les agents : un moteur de conteneurs, ou sur le PC (`off`). */
export type ContainerPref = "auto" | "podman" | "docker" | "off";

/** Un moteur de conteneurs trouvé sur le PC. */
export interface ContainerRuntime {
  kind: "podman" | "docker";
  path: string;
}

export interface Settings {
  theme: Theme;
  /** Accent de l'application (`#rrggbb`) ; `null` : le citron vert du thème. */
  accent: string | null;
  harnesses: Record<string, HarnessPrefs>;
  /** Harness qui fournit l'agent « Assistant » des nouveaux projets. */
  defaultHarness: string | null;
  writeMode: WriteMode;
  /** Échanges entre agents avant pause (garde-fou, au moins 1). */
  relayLimit: number;
  /** Moteur de conteneurs où tournent les agents. */
  containers: ContainerPref;
  /** Nombre maximal de sous-agents par agent. */
  subagentLimit: number;
  /** Dossiers du PC partagés avec les agents de tous les projets. */
  extraFolders: ExtraFolder[];
  /** Mode de chaque catégorie d'approbation ; absente : demander à chaque fois. */
  approvals: Partial<Record<ApprovalKind, ApprovalMode>>;
  /** Processeurs d'un conteneur d'agent. */
  cpus: Limit;
  /** Mémoire d'un conteneur d'agent. */
  memory: Limit;
  /** Raccourci clavier de l'arrêt d'urgence. */
  emergencyShortcut: string;
}

/** Ce qu'un arrêt d'urgence a arrêté. */
export interface StopReport {
  agents: number;
  containers: number;
}

/** Option de session ACP à choix : modèle (`model`), effort (`thought_level`)… */
export interface ConfigOption {
  id: string;
  name: string;
  category: string | null;
  currentValue: string;
  values: { value: string; name: string }[];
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
  options: ConfigOption[];
}

export type HarnessStatus =
  | { state: "detected" }
  | { state: "connecting" }
  | { state: "ready"; handshake: Handshake }
  | { state: "failed"; message: string };

/** Un harness détecté sur le PC (Claude Code, pi, Qwen Code, Codex…) :
 * le programme qui fait tourner des agents. */
export interface Harness {
  id: string;
  name: string;
  vendor: string;
  path: string;
  version: string | null;
  acp: { program: string; args: string[] } | null;
  enabled: boolean;
  status: HarnessStatus;
}

export interface LocalServer {
  id: string;
  name: string;
  baseUrl: string;
  models: string[];
  hasKey: boolean;
}

export interface Discovery {
  harnesses: Harness[];
  localServers: LocalServer[];
  containerRuntimes: ContainerRuntime[];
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
  harnesses: () => call<Discovery>("/api/harnesses"),
  scanHarnesses: () => call<void>("/api/harnesses/scan", { method: "POST" }),
  connectHarness: (id: string) => call<HarnessStatus>(`/api/harnesses/${id}/connect`, { method: "POST" }),
  settings: () => call<Settings>("/api/settings"),
  saveSettings: (s: Settings) =>
    call<Settings>("/api/settings", { method: "PUT", body: JSON.stringify(s) }),
  projectSettings: (id: string, s: ProjectSettingsBody) =>
    call<ProjectInfo>(`/api/projects/${id}/settings`, { method: "PUT", body: JSON.stringify(s) }),
  /** Sous-dossiers d'un dossier du dossier personnel (le dossier personnel par défaut). */
  folders: (path?: string) =>
    call<FolderListing>(path === undefined ? "/api/folders" : `/api/folders?path=${encodeURIComponent(path)}`),
  /** Arrêt d'urgence d'un projet, ou de toute l'application (`project` absent). */
  emergencyStop: (project?: string) =>
    call<StopReport>("/api/emergency-stop", { method: "POST", body: JSON.stringify(project ? { project } : {}) }),
  deleteProject: (id: string, confirm: string) =>
    call<void>(`/api/projects/${id}`, { method: "DELETE", body: JSON.stringify({ confirm }) }),
};

export function wsUrl(projectId: string, loc: Pick<Location, "protocol" | "host"> = location): string {
  const proto = loc.protocol === "https:" ? "wss" : "ws";
  return `${proto}://${loc.host}/ws/projects/${projectId}?token=${sessionToken()}`;
}

/** Couleur de présence stable d'un acteur : une des huit des jetons, à
 * n'employer qu'en pastille (jamais en surface ni en texte). */
export function actorColor(id: string): string {
  let h = 0;
  for (const c of id) h = (h * 31 + c.charCodeAt(0)) % 360;
  return `var(--presence-${(h % 8) + 1})`;
}
