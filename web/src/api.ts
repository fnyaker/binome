// Accès au moteur local : jeton de session, identité de l'acteur, API HTTP.

import type { Qualite } from "./qualite";
import type { Commande, EtatServices, TableauRecettes, Taille } from "./apercu";
import type { ImageRef } from "./chat";
import type { ModeleImage } from "./image";
import type { Diagnostic } from "./diagnostic";
import { sonnerieAllumee } from "./notifications";
import type { Catalogue } from "./harness";
import type { DuProjet, Resume } from "./nouvelles";
import type { Budget, Couts, Periode } from "./equipe";
import type { Preparation } from "./tournoi";
import type { Lieu, Lieux, Taille as TailleTerminal } from "./terminal";
import type { Flux, Probleme } from "./flux/modele";
import type { Recit } from "./flux/recits";
import type { VueBackend } from "./backend";
import type { CrateConnue, EtatRust } from "./rust";
import type { PluginDeCarte } from "./plugins";
import { tr } from "./langues/langue";

const TOKEN_KEY = "binome.token";

/** Le jeton arrive dans l'URL ouverte par le moteur (`#token=…`), puis reste
 * en mémoire de session pour ne pas traîner dans l'historique. Un autre
 * appareil (en HTTPS) a le sien, gardé d'une fois à l'autre. */
export function sessionToken(loc: Pick<Location, "protocol"> = location): string {
  if (loc.protocol === "https:") return localStorage.getItem(TOKEN_KEY) ?? "";
  const m = location.hash.match(/token=([A-Za-z0-9_-]+)/);
  if (m) {
    sessionStorage.setItem(TOKEN_KEY, m[1]);
    // Stryker disable next-line StringLiteral: le titre est ignoré par les navigateurs.
    history.replaceState(null, "", location.pathname + location.search);
  }
  return sessionStorage.getItem(TOKEN_KEY) ?? import.meta.env.VITE_BINOME_TOKEN ?? "";
}

export const garderJeton = (jeton: string) => localStorage.setItem(TOKEN_KEY, jeton);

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
  return { id, name: localStorage.getItem("binome.name") || SANS_NOM, kind: "human" };
}

/** Le nom de qui n'en a pas donné. */
export const SANS_NOM = tr("Humain");

const abonnesNom = new Set<(nom: string) => void>();
/** Appelle `f` quand la personne change de nom dans cet onglet ; rend de quoi arrêter. */
export function surNom(f: (nom: string) => void): () => void {
  abonnesNom.add(f);
  return () => abonnesNom.delete(f);
}

export function setLocalName(name: string) {
  localStorage.setItem("binome.name", name.trim() || SANS_NOM);
  for (const f of abonnesNom) f(localActor().name);
}

const ecrits = new Set<() => string>();
/** Dit au moteur ce que chaque projet ouvert a écrit (« projet pair compteur »,
 * vide : rien à attendre) ; rend de quoi arrêter. */
export function joindreEcrits(f: () => string): () => void {
  ecrits.add(f);
  return () => ecrits.delete(f);
}

/** Le jeton, qui demande (docs/acces-distant.md, « À plusieurs »), et ce que la
 * page a écrit, que le moteur attend avant d'agir. Un en-tête ne porte que de
 * l'ASCII. */
export const entetes = (): Record<string, string> => {
  const dits = [...ecrits].map((f) => f()).filter(Boolean);
  return { ...signature(), ...(dits.length ? { "x-binome-ecrits": dits.join(",") } : {}) };
};
const signature = () => ({
  "x-binome-token": sessionToken(),
  "x-binome-acteur": JSON.stringify(localActor()).replace(/[^ -~]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`),
});

/** Où s'ouvre une application à fenêtre (docs/apercu.md § 4). */
export type GraphicApps = "card" | "desktop" | "desktopX11";
export type PreviewTests = "now" | "after" | "off";
export type WriteMode = "direct" | "suggestion";
/** Thème : Encre (sombre), Papier (clair) ou celui du système. */
export type Theme = "system" | "encre" | "papier";

/** Les catégories d'actions d'agent qui demandent l'accord de l'humain
 * (voir `docs/securite.md`). */
/** Qui signe les commits. */
export interface AuteurGit {
  name: string;
  email: string;
}

export type ApprovalKind = "permission" | "delete" | "commit" | "push" | "pull" | "network" | "flow" | "card" | "merge" | "backend" | "image";
/** Demander à chaque fois, la première fois, ou jamais. */
export type ApprovalMode = "ask" | "first" | "auto";
/** Une option de modèle de projet qu'un agent veut ajouter (docs/modeles-de-projet.md § 4). */
export type ProjectOptions = "demander" | "autoriser" | "refuser";
export type ExplainLevel = "off" | "short" | "detailed" | "beginner";
/** Limite d'une ressource d'un conteneur : défaut prudent, aucune, ou une
 * valeur (cœurs pour `cpus`, Mo pour `memory`). */
export type Limit = "auto" | "none" | number;

/** Réseau d'un conteneur d'agent : seulement les domaines listés (le plus
 * sûr, par défaut), tout sauf les domaines bloqués, ou le réseau du PC
 * (voir `docs/securite.md`). */
export type NetworkMode = "allowlist" | "blocklist" | "unlimited";
/** Navigateur des agents : aucun, selon les règles du réseau (le plus sûr,
 * par défaut), ou tout Internet (voir `docs/navigateur.md`). */
export type BrowserAccess = "off" | "rules" | "open";

/** Un dossier par fil, réuni au projet à chaque étape (par défaut), tous dans
 * celui du projet, ou une copie à relire (docs/partage-fils.md, docs/copies.md). */
export type Workspace = "shared" | "project" | "copy";

/** Les efforts qu'on peut demander à un agent dans un fil ; `null` : pas de
 * borne. */
export interface EffortRange {
  min: string | null;
  max: string | null;
  /** Hors de la plage, c'est refusé ; sinon, seulement déconseillé. */
  strict: boolean;
}

/** Qui transcrit la voix : Binome (modèle local), l'outil de dictée du PC,
 * ou personne (pas de micro). Voir `docs/voix.md`. */
export type VoiceBusy = "wait" | "interrupt";
export type VoiceSensitivity = "low" | "normal" | "high";
export type VoiceEngine = "binome" | "tool" | "off";
/** Quand un message se lit à voix haute (docs/lecture.md) : au bouton, aussi
 * pendant que l'agent répond, ou jamais. */
export type Speech = "button" | "auto" | "off";

/** Un modèle qui prend le relais (docs/pannes.md) ; `null` : celui du harness. */
export interface Secours {
  harness: string;
  model?: string | null;
  effort?: string | null;
}

/** Un rôle d'agent, partagé par les projets (docs/roles.md). */
export interface Role {
  id: string;
  name: string;
  prompt: string;
  /** Le modèle donné à l'agent quand il reçoit ce rôle. */
  advised?: Secours | null;
  /** Il lit et discute, mais ne change pas le projet. */
  readOnly?: boolean;
}

/** Une famille d'outils de Binome (docs/securite.md § 2). */
export type FamilleOutils = "canevas" | "cartes" | "fichiers" | "recettes" | "flux" | "git" | "connaissances";

/** Un accord donné une fois et retenu depuis. */
export interface Accord {
  agentId: string;
  /** Absent : l'agent n'est plus dans le projet. */
  agentName?: string;
  kind: ApprovalKind;
  /** Le domaine ouvert, pour un accès réseau. */
  domain?: string;
  at: string;
}

/** Un agent qui cumule contenu extérieur, données privées et réseau libre. */
export interface Risque {
  agentId: string;
  constat: string;
  /** À faire tous. */
  gestes: string[];
}

/** Ce qu'un projet ou un agent remplace ; absent (ou `null`) : hérité. */
export interface Overrides {
  writeMode?: WriteMode | null;
  containers?: ContainerPref | null;
  /** Projet seulement. */
  relayLimit?: number | null;
  cpus?: Limit | null;
  memory?: Limit | null;
  /** Une catégorie absente hérite. */
  approvals?: Partial<Record<ApprovalKind, ApprovalMode>>;
  network?: NetworkMode | null;
  /** Identifiants des listes toutes faites cochées. */
  networkLists?: string[] | null;
  /** Domaines perso autorisés (liste blanche). */
  networkAllow?: string[] | null;
  /** Domaines perso bloqués (liste noire). */
  networkBlock?: string[] | null;
  browser?: BrowserAccess | null;
  graphicApps?: GraphicApps | null;
  /** Podman dans les conteneurs, projet seulement (docs/conteneurs.md). */
  nestedPodman?: boolean | null;
  /** Un conteneur par projet, projet seulement (docs/conteneur-de-projet.md). */
  projectContainer?: boolean | null;
  strongBarrier?: boolean | null;
  /** L'auteur des commits de ce projet. */
  gitIdentity?: AuteurGit | null;
  terminalPc?: boolean | null;
  codeDiagnostics?: boolean | null;
  /** Familles d'outils de Binome retirées. */
  toolsOff?: FamilleOutils[] | null;
  /** Motifs de commandes refusées d'office, puis toujours demandées. */
  commandBlock?: string[] | null;
  commandAsk?: string[] | null;
  /** Contexte max en jetons, pour tous les modèles (voir docs/contexte.md). */
  contextMax?: number | null;
  /** Seuil de compactage en % du contexte max (0 : jamais). */
  compactAt?: number | null;
  /** Calme attendu avant qu'une observation se déclenche, en ms. */
  observationDelay?: number | null;
  /** Bus des cartes : événements par seconde et par carte. */
  busRate?: number | null;
  /** Ce que ce niveau ajoute à la consigne de l'application (docs/methodes.md § 5). */
  agentGuidance?: string | null;
  workspace?: Workspace | null;
  /** Les modèles qui prennent le relais, dans l'ordre (docs/pannes.md). */
  modelFallback?: Secours[] | null;
  /** Minutes avant de réessayer le premier modèle (0 : à la demande). */
  fallbackReturn?: number | null;
  harnessRestarts?: number | null;
  /** Ce que ce niveau peut dépenser ; ne s'hérite pas (docs/couts.md). */
  budget?: Budget | null;
  /** % d'une limite d'abonnement où commence le mode économie (0 : jamais). */
  economyAt?: number | null;
  economyResume?: boolean | null;
  /** Voix : projet seulement. */
  voiceEngine?: VoiceEngine | null;
  voiceModel?: string | null;
  voiceLanguage?: string | null;
  voiceAutoSend?: boolean | null;
  voicePause?: number | null;
  voiceDelay?: number | null;
  voiceCondenser?: string | null;
  voiceBusy?: VoiceBusy | null;
  voiceSensitivity?: VoiceSensitivity | null;
  speech?: Speech | null;
  speechVoice?: string | null;
  /** En pour cent. */
  speechSpeed?: number | null;
  /** Projet seulement, comme `voiceReply`. */
  speechLanguage?: string | null;
  voiceReply?: boolean | null;
  /** Cartes : projet seulement (docs/cartes.md). */
  cardNetwork?: CardNetwork | null;
  cardHistory?: boolean | null;
  /** Place des versions des fichiers, en Mo (0 : ne rien garder), projet seulement. */
  codeHistory?: number | null;
  /** Connaissances (docs/connaissances.md § 6) ; les trois premiers, projet seulement. */
  knowledge?: "on" | "off" | null;
  knowledgeModel?: "auto" | "off" | null;
  knowledgeExclude?: string[] | null;
  knowledgeCitations?: boolean | null;
  agentMemory?: boolean | null;
  /** Apprendre en travaillant (docs/apprentissage.md § 1). */
  explainLevel?: ExplainLevel | null;
  tryFirst?: boolean | null;
  confidenceBadge?: boolean | null;
  projectOptions?: ProjectOptions | null;
  /** Méthodes (docs/methodes.md § 5). */
  methods?: boolean | null;
  projectMethods?: ProjectOptions | null;
  sharedMethods?: ProjectOptions | null;
  /** Minutes avant qu'un fichier réservé se libère (0 : jamais), projet seulement. */
  reserveMinutes?: number | null;
  /** Images jointes et clips, projet seulement (docs/captures.md). */
  imageMaxMb?: number | null;
  imageMaxCount?: number | null;
  clipSeconds?: number | null;
  clipFrames?: number | null;
  /** Versions montrées, projet seulement (docs/apercu.md § 6). */
  previewFirst?: boolean | null;
  previewTests?: PreviewTests | null;
  previewPending?: number | null;
  testsGuard?: boolean | null;
  defectMinutes?: number | null;
  /** Flux de travail, projet seulement (docs/flux.md). */
  flowLimit?: number | null;
  flowStepMinutes?: number | null;
  flowMinutes?: number | null;
  flowDepth?: number | null;
  flowHistory?: number | null;
  flowVersions?: number | null;
  /** Le Rust des cartes et des flux (docs/rust.md). */
  rustCrates?: string[] | null;
  rustCacheMb?: number | null;
  /** Dossier des fichiers déposés, dans le dossier de travail (projet seulement). */
  dropFolder?: string | null;
  /** Sauvegarde automatique toutes les n heures (0 : jamais), projet seulement. */
  backupEvery?: number | null;
  /** Sauvegarde des fichiers du projet, projet seulement. */
  backupFiles?: boolean | null;
}

/** Le réseau des cartes : carte par carte, toutes, aucune (docs/cartes.md). */
export type CardNetwork = "ask" | "all" | "none";

/** Contexte réglé pour un modèle ; absent : le défaut (annoncé, 80 %). */
export interface ModelContext {
  contextMax?: number | null;
  compactAt?: number | null;
}

/** Un résumé de passation, écrit par un agent avant un compactage. */
export interface Handoff {
  id: string;
  agentId: string;
  agentName: string;
  at: string;
  reason: "threshold" | "command" | "harness" | "snapshot";
  way: "harness" | "session";
  used: number;
  max: number | null;
  text: string;
}

/** Un secret déclaré : son nom (celui de la variable d'environnement) et,
 * dans un projet, les agents qui le reçoivent (absent : tous). Sa valeur
 * reste dans le trousseau du système. */
export interface SecretRef {
  name: string;
  agents?: string[] | null;
}

/** Un agent : participant IA du projet, fourni par un harness. */
export interface ProjectAgent extends Overrides {
  id: string;
  name: string;
  /** Identifiant du harness qui le fait tourner (`opencode`, `claude`…). */
  harness: string;
  model: string | null;
  effort: string | null;
  /** Les autres options de son harness qu'il change (mode, vitesse…) : l'id
   * de l'option et sa valeur. */
  options?: Record<string, string>;
  /** La machine où il travaille ; absent ou `null` : celle de son harness. */
  machine?: string | null;
  /** L'id de son rôle ; `null` ou absent : aucun. */
  role?: string | null;
  /** Dans combien de fils il travaille à la fois ; absent ou `null` : le
   * défaut (`instancesParDefaut`). */
  maxInstances?: number | null;
  /** Les efforts qu'on peut lui demander dans un fil ; absent ou `null` : tous. */
  efforts?: EffortRange | null;
  /** Ce pour quoi il est là le temps d'un travail : l'étape d'un flux
   * (`flux:…`), un tournoi (`flux:tournoi-…`). */
  spawnedBy?: string | null;
  /** Identifiant de l'agent dont un agent de passage est la copie. */
  basedOn?: string | null;
  /** Les dossiers supplémentaires qu'il voit : absent ou `null`, tous ;
   * sinon leurs noms. */
  folders?: string[] | null;
  /** Les serveurs MCP ajoutés qu'il reçoit : absent ou `null`, ceux donnés
   * d'office ; sinon leurs noms. */
  mcp?: string[] | null;
}

/** Une variable d'environnement ou un en-tête ; `${secret:NOM}` est remplacé
 * au lancement. */
export interface VariableMcp {
  name: string;
  value: string;
}

/** Un serveur MCP ajouté par l'humain (voir `docs/serveurs-mcp.md`). */
export type ServeurMcp = {
  name: string;
  /** Donné d'office aux agents sans sélection. */
  everyone: boolean;
  /** Ports du PC à ouvrir dans un conteneur au réseau filtré. */
  ports?: number[];
} & (
  | { kind: "command"; command: string; args: string[]; env: VariableMcp[] }
  | { kind: "http" | "sse"; url: string; headers: VariableMcp[] }
  /** Un service relié (docs/services-relies.md) : seule sa rubrique le change. */
  | { kind: "service"; connexion: string; ecriture: boolean }
);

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
  /** Pourquoi ce dossier ne peut pas être choisi ; `null` : il peut l'être. */
  refused: string | null;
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
  /** Plus récent que cette version de Binome : lecture seule. */
  readOnly?: boolean;
  /** Accent propre au projet (`#rrggbb`) ; absent : celui des réglages. */
  accent?: string | null;
  /** Dossiers propres au projet, en plus de ceux des réglages. */
  extraFolders?: ExtraFolder[];
  /** Serveurs MCP propres au projet, en plus de ceux des réglages. */
  mcpServers?: ServeurMcp[];
  /** Dossier de travail choisi ; absent : `espace-agents`. */
  workdir?: string | null;
  /** Secrets propres au projet (noms seulement). */
  secrets?: SecretRef[];
}

/** Ce que les réglages du projet envoient au moteur : les réglages remplacés
 * sont à plat, à côté des autres champs. */
export interface ProjectSettingsBody extends Overrides {
  agents: ProjectAgent[];
  accent: string | null;
  extraFolders: ExtraFolder[];
  mcpServers: ServeurMcp[];
  workdir: string | null;
  archived: boolean;
}

/** Préférences d'un harness : actif, modèle et effort par défaut. */
export interface HarnessPrefs {
  enabled: boolean;
  model: string | null;
  effort: string | null;
  /** Où travaillent ses agents ; absent ou `null` : là où il y a de la place. */
  machine?: string | null;
  /** Contexte de chaque modèle, par valeur de l'option `model`. */
  models?: Record<string, ModelContext>;
}

/** Où tournent les agents : un moteur de conteneurs, ou sur le PC (`off`). */
export type ContainerPref = "auto" | "podman" | "docker" | "off";

/** Un moteur de conteneurs trouvé sur le PC. */
export interface ContainerRuntime {
  kind: "podman" | "docker";
  path: string;
}

export interface Settings {
  /** Le code de la langue ; absent : celle du premier navigateur. */
  language?: string;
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
  /** Dossiers du PC partagés avec les agents de tous les projets. */
  extraFolders: ExtraFolder[];
  /** Serveurs MCP proposés aux agents de tous les projets. */
  mcpServers?: ServeurMcp[];
  /** Modèles d'images, réglés par l'humain (docs/images.md § 4). */
  imageModels?: ModeleImage[];
  /** Mode de chaque catégorie d'approbation ; absente : demander à chaque fois. */
  approvals: Partial<Record<ApprovalKind, ApprovalMode>>;
  /** Processeurs d'un conteneur d'agent. */
  cpus: Limit;
  /** Mémoire d'un conteneur d'agent. */
  memory: Limit;
  /** Ce que cet ordinateur offre à tous les conteneurs ensemble, en cœurs et en Mo. */
  machineCores: Limit;
  machineMemory: Limit;
  /** Raccourci clavier de l'arrêt d'urgence. */
  emergencyShortcut: string;
  network: NetworkMode;
  networkLists: string[];
  networkAllow: string[];
  networkBlock: string[];
  /** Navigateur des agents. */
  toolsOff: FamilleOutils[];
  commandBlock: string[];
  commandAsk: string[];
  browser: BrowserAccess;
  /** Où s'ouvrent les applications à fenêtre. */
  graphicApps: GraphicApps;
  /** Podman dans les conteneurs du projet. */
  nestedPodman: boolean;
  /** Tout ce qui tourne en conteneur part dans celui du projet. */
  projectContainer: boolean;
  strongBarrier: boolean;
  /** L'auteur des commits ; absent : la configuration de Git sur le PC. Un nom et
   * une adresse vides l'oublient. */
  gitIdentity?: AuteurGit;
  /** Ouvrir un terminal hors conteneur, sur le PC (docs/terminal.md). */
  terminalPc: boolean;
  /** Les diagnostics d'un serveur de langage (docs/code.md § 6). */
  codeDiagnostics: boolean;
  /** Secrets de l'application (noms seulement) : ils se changent par
   * `api.putSecret`, jamais par l'enregistrement des réglages. */
  secrets: SecretRef[];
  /** Calme attendu avant qu'une observation se déclenche, en ms (1000). */
  observationDelay: number;
  /** Bus des cartes : événements par seconde et par carte (docs/cartes.md § 12). */
  busRate: number;
  /** La façon de travailler donnée aux agents ; vide : celle de Binome (docs/conversation.md). */
  agentGuidance: string;
  /** Où travaille un agent (docs/partage-fils.md, docs/copies.md). */
  workspace: Workspace;
  /** Quand un agent tombe en panne (docs/pannes.md). */
  modelFallback: Secours[];
  roles: Role[];
  fallbackReturn: number;
  harnessRestarts: number;
  /** Ce que tous les projets réunis peuvent dépenser (docs/couts.md). */
  budget: Budget;
  /** Prévenir quand la dépense atteint ce montant, en centimes (0 : jamais). */
  costAlert: number;
  economyAt: number;
  economyResume: boolean;
  /** Qui transcrit la voix. */
  voiceEngine: VoiceEngine;
  /** `auto` : le premier modèle installé. */
  voiceModel: string;
  /** `auto` : détectée. */
  voiceLanguage: string;
  /** Le texte dicté part sans attendre. */
  voiceAutoSend: boolean;
  /** Conversation continue (docs/conversation-vocale.md) : silence qui finit
   * une demande, puis délai pour l'annuler, en ms. */
  voicePause: number;
  voiceDelay: number;
  /** `<serveur local>/<modèle>` ; vide : la demande part telle quelle. */
  voiceCondenser: string;
  /** Une demande dite pendant qu'un agent travaille. */
  voiceBusy: VoiceBusy;
  voiceSensitivity: VoiceSensitivity;
  /** Lire les messages à voix haute (docs/lecture.md). */
  speech: Speech;
  /** `auto`, ou l'id d'une voix de `VoiceStatus.voices`. */
  speechVoice: string;
  /** En pour cent. */
  speechSpeed: number;
  /** `auto`, ou `fr`, `en`… */
  speechLanguage: string;
  /** La conversation vocale lit les réponses. */
  voiceReply: boolean;
  /** Les phrases qui commandent, au lieu d'être envoyées. */
  voiceWords: { stop: string[]; wait: string[]; cancel: string[] };
  /** Touche « maintenir pour parler ». */
  voiceShortcut: string;
  /** Dossier des modèles ; `null` : `~/Binome/modeles`. */
  modelsDir: string | null;
  /** Réseau des cartes des canevas qui ne le règlent pas. */
  cardNetwork: CardNetwork;
  /** Historique du code des cartes. */
  cardHistory: boolean;
  /** Place des versions des fichiers d'un projet, en Mo ; 0 : ne rien garder (docs/code.md § 2). */
  codeHistory: number;
  /** Recherche dans le projet ; `off` efface l'index (docs/connaissances.md § 6). */
  knowledge: "on" | "off";
  /** Recherche par le sens, avec le modèle installé. */
  knowledgeModel: "auto" | "off";
  /** Motifs jamais indexés. */
  knowledgeExclude: string[];
  /** Les agents citent leurs sources. */
  knowledgeCitations: boolean;
  /** Les agents écrivent dans la mémoire du projet. */
  agentMemory: boolean;
  /** Ce que les agents expliquent de leurs choix (docs/apprentissage.md § 1). */
  explainLevel: ExplainLevel;
  /** Ils attendent la proposition de l'humain avant de donner la leur. */
  tryFirst: boolean;
  /** Ils disent ce qui est incertain, et leurs sources. */
  confidenceBadge: boolean;
  /** Les options de modèle de projet que veulent ajouter les agents. */
  projectOptions: ProjectOptions;
  /** Les méthodes sont données aux agents (docs/methodes.md § 5). */
  methods: boolean;
  /** Celles que les agents écrivent, pour le projet et pour tous. */
  projectMethods: ProjectOptions;
  sharedMethods: ProjectOptions;
  reserveMinutes: number;
  /** Dossier des fichiers déposés ou collés, relatif au dossier de travail. */
  dropFolder: string;
  /** Taille d'une image jointe, en Mo, et nombre par message (docs/captures.md). */
  imageMaxMb: number;
  imageMaxCount: number;
  /** Durée d'un clip, en secondes, et images qu'il garde. */
  clipSeconds: number;
  clipFrames: number;
  /** Montrer une version avant tous les tests (docs/apercu.md § 6). */
  previewFirst: boolean;
  /** Quand partent les tests complets d'une version montrée. */
  previewTests: PreviewTests;
  /** Versions montrées en attente d'un avis, au plus. */
  previewPending: number;
  /** Des tests retirés ou changés attendent l'accord de l'humain (docs/qualite.md). */
  testsGuard: boolean;
  /** De petits défauts glissés dans le code changé ; 0 : à la demande seulement. */
  defectMinutes: number;
  /** Flux de travail (docs/flux.md). */
  flowLimit: number;
  flowStepMinutes: number;
  flowMinutes: number;
  flowDepth: number;
  flowHistory: number;
  flowVersions: number;
  /** Les crates que prennent les modules Rust : `nom@version` (docs/rust.md). */
  rustCrates: string[];
  /** Ce que gardent leurs compilations, par projet, en Mio. */
  rustCacheMb: number;
  /** Raccourci qui capture l'écran partagé. */
  captureShortcut: string;
  /** Une sauvegarde automatique toutes les n heures (0 : jamais). */
  backupEvery: number;
  /** Les fichiers du projet (`espace-agents`) aussi. */
  backupFiles: boolean;
  /** Chercher des versions plus récentes chaque jour, ou à la demande. */
  updateCheck: "daily" | "manual";
  /** Les versions des harness choisies, par paquet ; réglées par `choisirVersions`. */
  harnessVersions: Record<string, string>;
  /** Place du journal technique, en Mo ; 0 : éteint. */
  journalSize: number;
  /** Les raccourcis changés par l'humain, par action (docs/reperes.md § 1). */
  shortcuts: Record<string, string>;
  /** Dossier des sauvegardes ; `null` : `~/Binome/sauvegardes`. */
  backupDir: string | null;
  /** Une sauvegarde gardée par jour, puis par semaine. */
  backupDays: number;
  backupWeeks: number;
  /** Noms jamais sauvegardés. */
  backupExclude: string[];
}

/** Les réglages de l'accès distant (docs/acces-distant.md) ; ils se changent
 * par `api.reglerAcces`, sur la machine où tourne Binome. */
export interface AccesDistant {
  actif: boolean;
  mode: "tailscale" | "certificat";
  /** Le nom ou l'adresse du PC, vu des autres appareils. */
  nom: string;
  /** Aperçus d'applications montrés à la fois. */
  apercus: number;
}

export interface AppareilAssocie {
  id: string;
  nom: string;
  /** Qui s'en sert ; vide : associé avant qu'on le demande. */
  personne: string;
  associeLe: string;
  vuLe: string | null;
  /** Peut changer les réglages, les secrets, et supprimer. */
  reglages: boolean;
  /** Peut ouvrir un terminal (docs/terminal.md). */
  terminal: boolean;
  /** Au propriétaire : il peut tout, et associer d'autres appareils. */
  proprietaire: boolean;
  /** Celui d'où vient la demande. */
  cetAppareil: boolean;
}

/** Ce que peut faire celui qui demande (`GET /api/moi`). */
export interface Moi {
  surLaMachine: boolean;
  proprietaire: boolean;
  reglages: boolean;
  terminal: boolean;
}

/** L'état de l'accès distant (`GET /api/acces`). */
export interface EtatAcces {
  /** L'adresse à ouvrir ; `null` : fermé. */
  adresse: string | null;
  erreur: string | null;
  appareils: AppareilAssocie[];
  /** Les adresses du PC sur ses réseaux privés. */
  adresses: string[];
  tailscale: { installe: boolean; nom: string | null; commandes: string[] };
  reglages: AccesDistant;
}

/** Un PC ou un worker relié à ce Binome (docs/connecteur.md). */
export interface Machine {
  id: string;
  nom: string;
  inscriteLe: string;
  vueLe: string;
  reliee: boolean;
  /** Installée pour servir Binome, sans personne devant (docs/workers.md). */
  worker: boolean;
  /** Ce qu'elle offrait à sa dernière connexion ; 0 : elle ne l'a pas dit. */
  moyens: { coeurs: number; memoireMo: number };
  /** Il rend son travail pour s'éteindre (docs/eteindre.md). */
  arret: ArretMachine | null;
}

export interface ArretMachine {
  etape: { genre: "enCours" | "pret" } | { genre: "bloque"; raison: string };
  /** Le projet dont le dossier s'échange. */
  projet: string | null;
  faits: number;
  total: number;
  /** Le début de cette étape. */
  depuis: string;
  /** Ce qui reste sur ce PC. */
  restes: { projet: string; raison: string; fichiers: string[]; nombre: number }[];
}

export interface EtatMachines {
  /** Où un autre PC joint ce Binome ; `null` : l'accès distant est fermé. */
  adresse: string | null;
  machines: Machine[];
}

/** Un service relié par sa page, ou à relier (docs/services-relies.md). */
export interface ServiceRelie {
  id: string;
  nom: string;
  /** Binome le connaît : son adresse n'est pas à donner. */
  livre: boolean;
  parties: { id: string; nom: string; reliee: boolean }[];
  relie: boolean;
  /** Le service a retiré l'accès. */
  aRelier: boolean;
  compte: string | null;
  ecriture: boolean;
  tous: boolean;
  /** L'identifiant qu'il exige est déjà gardé. */
  client: boolean;
  /** L'humain est sur sa page. */
  attend: boolean;
  erreur: string | null;
}

export interface ServicesRelies {
  services: ServiceRelie[];
  /** La page de retour ne s'ouvrira pas sur cet appareil. */
  aColler: boolean;
  /** Où un service renvoie, à lui déclarer s'il le demande. */
  retour: string;
  /** Où créer l'identifiant qu'exige Google, et le retour à y déclarer. */
  google: { page: string; retour: string | null };
}

/** Ce que l'humain permet à un service. */
export interface LiaisonVoulue {
  parties: string[];
  adresse?: string;
  ecriture: boolean;
  tous: boolean;
  client?: { id: string; secret: string };
}

export interface CodeMachine {
  /** À coller sur la machine à relier. */
  commande: string;
  /** Celui de ce Binome : un worker, qui le télécharge, doit avoir le même. */
  processeur: string;
  invitation: string;
  secondes: number;
}

export interface CodeAcces {
  code: string;
  url: string;
  /** Le QR, en SVG. */
  qr: string;
  secondes: number;
  /** L'appareil qui le donne sera au propriétaire. */
  proprietaire: boolean;
}

/** Une chose que Binome garde sur le disque (docs/entretien.md § 1). */
export interface LignePlace {
  cle: string;
  nom: string;
  detail?: string;
  octets: number;
  /** Ce que son nettoyage rend. */
  rendus: number;
  /** Ce qui sera perdu. */
  perte: string;
  /** Pourquoi elle ne se nettoie pas en ce moment. */
  sert?: string;
}

export interface PostePlace {
  cle: "images" | "modeles" | "compilations" | "corbeille" | "sauvegardes" | "versions";
  nom: string;
  aide: string;
  octets: number;
  lignes: LignePlace[];
  erreurs?: string[];
}

export interface Place {
  /** Du disque des projets ; `null` : le PC ne l'a pas dit. */
  libre: number | null;
  taille: number | null;
  postes: PostePlace[];
}

/** Internet manque-t-il à ce PC (docs/entretien.md § 4) ? */
export interface Connexion {
  internet: boolean;
  /** Vides quand Internet est là. */
  marche: string[];
  attend: string[];
}

/** La fin du journal technique du moteur (docs/entretien.md § 3). */
export interface JournalTechnique {
  /** La plus récente à la fin. */
  lignes: string[];
  octets: number;
  /** L'export en a plus. */
  coupe: boolean;
}

/** Un paquet npm qu'installe Binome (docs/entretien.md § 2). */
export interface PaquetHarness {
  nom: string;
  /** Celle que Binome installe et lance. */
  version: string;
  origine: string;
  /** La dernière publiée ; `null` : pas encore vue. */
  derniere: string | null;
  nouvelle: boolean;
}

export interface VersionsHarness {
  id: string;
  nom: string;
  /** Vide : Binome ne sait pas vérifier ce harness. */
  paquets: PaquetHarness[];
  /** Ce qu'annonce la commande du PC. */
  surCePc: string | null;
  pcAncien: boolean;
}

export interface MisesAJour {
  /** Quand la dernière vérification a abouti. */
  quand: string | null;
  enCours: boolean;
  erreurs: string[];
  binome: {
    version: string;
    commit: string;
    date: string;
    /** Les commandes à taper, dans l'ordre. */
    marche: string[];
  } & ({ etat: "a-jour" } | { etat: "nouvelle"; texte: string } | { etat: "inconnu"; pourquoi: string });
  harness: VersionsHarness[];
}

/** Une sauvegarde d'un projet (docs/sauvegardes.md). */
export interface Sauvegarde {
  nom: string;
  projet: string;
  at: string;
  raison: "automatique" | "manuelle" | "conversion" | "avant-restauration";
  format: number;
  fichiers: number;
  /** Ce qu'elle ajoute sur le disque. */
  octets: number;
  avecFichiers: boolean;
  illisibles?: string[];
}

/** Les sauvegardes d'un projet, la plus récente d'abord. */
export interface ProjetSauvegarde {
  id: string;
  nom: string;
  /** Faux : supprimé, une restauration le ramène. */
  existe: boolean;
  sauvegardes: Sauvegarde[];
  erreur: string | null;
}

/** Un outil de dictée du PC (VoxType, hyprwhspr…). */
export interface VoiceTool {
  id: string;
  name: string;
  path: string;
  version: string | null;
  /** Le binaire répond et son service tourne. */
  working: boolean;
  service: "active" | "inactive" | null;
  shortcut: string | null;
  /** Binome sait déclencher son enregistrement. */
  controllable: boolean;
}

export type ModelState = "absent" | "partial" | "installed" | "downloading" | "error";

/** Un modèle du catalogue, ou trouvé chez un outil du PC (`source`). */
export interface VoiceModel {
  id: string;
  name: string;
  engine: "whisper" | "parakeet" | "silero" | "granite" | "supertonic";
  /** `sens` : la recherche par le sens (docs/connaissances.md § 2). */
  usage: "transcription" | "vad" | "sens" | "lecture";
  size: number;
  languages: string;
  license: string;
  why: string;
  source: string | null;
  state: ModelState;
  received: number;
  message: string | null;
  usable: boolean;
  reason: string | null;
  removable: boolean;
}

/** Un événement du flux de progression des téléchargements. */
export interface ModelProgress {
  id: string;
  state: ModelState;
  received: number;
  total: number;
  message: string | null;
}

/** Ce que fait le bouton micro. */
export type VoiceAction =
  | { kind: "record"; model: string }
  | { kind: "propose" }
  | { kind: "tool"; tool: string }
  | { kind: "off" };

/** Une voix prête à lire : de Supertonic, de Piper ou d'un serveur Kokoro. */
export interface VoiceName {
  id: string;
  name: string;
  source: string;
  french: boolean;
}

/** Une phrase à lire ; `voix` et `vitesse` : à la place de celles des réglages. */
export interface PhraseALire {
  texte: string;
  projet?: string;
  agent?: string | null;
  voix?: string;
  vitesse?: number;
}

/** L'état de la voix (`GET /api/voix`). */
export interface VoiceStatus {
  settings: { engine: VoiceEngine; model: string; language: string; autoSend: boolean; shortcut: string; speech: Speech; reply: boolean };
  tools: VoiceTool[];
  models: VoiceModel[];
  /** Les voix qui peuvent lire les messages. */
  voices: VoiceName[];
  engines: string[];
  modelsDir: string;
  action: VoiceAction;
}

/** Ce qu'a donné une transcription. */
export interface Transcript {
  text: string;
  heard: boolean;
  language: string;
  duration: number;
  elapsedMs: number;
  model: string;
}

/** Une liste toute faite de domaines. */
export interface NetworkList {
  id: string;
  name: string;
  group: string;
  domains: string[];
}

/** Les listes toutes faites (`GET /api/network-lists`) ; la liste du
 * fournisseur dépend du harness de l'agent. */
export interface NetworkCatalog {
  provider: { id: string; name: string; harnesses: Record<string, string[]> };
  lists: NetworkList[];
}

/** Un secret tel que l'interface le voit : jamais sa valeur. */
export interface SecretView {
  name: string;
  agents?: string[];
  hasValue: boolean;
}

export interface SecretsView {
  app: SecretView[];
  project: SecretView[];
}

/** Ce que décrit une entrée du journal d'audit. */
export type AuditKind = "tool" | "command" | "file" | "network" | "approval";

export interface AuditEntry {
  seq: number;
  at: string;
  agentId: string;
  agentName: string;
  kind: AuditKind;
  action: string;
  detail: string;
  outcome: string;
}

/** Filtre de lecture du journal d'audit ; un champ vide ne filtre pas. */
export interface AuditFilter {
  agent?: string;
  kind?: AuditKind | "";
  q?: string;
  /** Entrées plus anciennes que ce numéro. */
  before?: number;
  limit?: number;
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

/** Une machine où un agent peut travailler (docs/machines.md). */
export interface LieuDeTravail {
  nom: string;
  allumee: boolean;
}

export interface Discovery {
  harnesses: Harness[];
  localServers: LocalServer[];
  containerRuntimes: ContainerRuntime[];
  machines: LieuDeTravail[];
  scanning: boolean;
}

/** Les abonnements de cet appareil aux notifications (docs/sonner.md). */
export interface EtatSonnerie {
  /** La clé de Binome, à donner au navigateur. */
  cle: string;
  /** `erreur` : ce que le service a répondu au dernier envoi raté. */
  abonnements: { adresse: string; erreur: string | null }[];
}

export interface AbonnementSonnerie {
  adresse: string;
  p256dh: string;
  auth: string;
}

async function call<T>(path: string, init: RequestInit = {}): Promise<T> {
  const res = await fetch(path, {
    ...init,
    headers: {
      "content-type": "application/json",
      ...entetes(),
    },
  });
  if (!res.ok) throw new Error(`${res.status} ${await res.text()}`);
  if (res.status === 202 || res.status === 204) return undefined as T;
  return res.json() as Promise<T>;
}

/** Une version du code d'une carte (docs/cartes.md § 10). */
export interface VersionCarte {
  n: number;
  at: string;
  actorId: string;
  actorName: string;
  summary: string;
}

export interface CodeVersion extends VersionCarte {
  html: string;
  css: string;
  js: string;
  /** Son module Rust ; vide, elle n'en a pas. */
  rust: string;
  /** Le programme de son back-end ; vide, elle n'en a pas. */
  backend: string;
  /** Le manifeste en JSON. */
  manifest: string;
}

/** Un paramètre d'un modèle (docs/modeles.md § 2). */
export interface Parametre {
  nom: string;
  libelle: string;
  sorte: "texte" | "nombre" | "case" | "choix" | "fichier" | "sujet" | "agent" | "role" | "liste";
  defaut?: unknown;
  aide?: string;
  /** Pour un fichier : le motif de ceux qu'on propose. */
  motif?: string;
  /** Dans une liste : montré seulement si un autre champ a cette valeur (`regle=file`). */
  si?: string;
  choix?: { valeur: string; libelle: string }[];
  champs?: Parametre[];
}

/** Un modèle, sans son code. */
export interface ModeleInfo {
  /** `plugin` : son id est `<plugin>:<id>` (docs/plugins.md). */
  niveau: "livre" | "commun" | "projet" | "plugin";
  id: string;
  nom: string;
  version: number;
  description: string;
  parametres: Parametre[];
  /** Un modèle de canevas : il pose des notes, des cartes et des sous-canevas. */
  canevas: boolean;
  largeur: number;
  hauteur: number;
}

/** Un appel des routes des cartes : l'erreur porte le message du moteur, tel
 * quel, pour la carte ou l'humain. */
async function appelCarte<T>(path: string, body?: unknown, method = "POST"): Promise<T> {
  const res = await fetch(path, {
    ...(body === undefined && method === "POST" ? {} : { method, body: JSON.stringify(body) }),
    headers: { "content-type": "application/json", ...entetes() },
  });
  const texte = await res.text();
  if (!res.ok) throw new Error(texte || tr("Erreur {status}", { status: res.status }));
  return (texte ? JSON.parse(texte) : undefined) as T;
}

const routeCarte = (projet: string, carte: string, reste: string) =>
  `/api/projects/${encodeURIComponent(projet)}/cartes/${encodeURIComponent(carte)}${reste}`;

/** Les routes des cartes HTML/JS (docs/cartes.md). */
export const carteApi = {
  /** L'adresse de la page de la carte sur l'origine des cartes, et son réseau. */
  adresse: (projet: string, carte: string, hote: string, theme: string | null, gels = 0) => {
    const q = new URLSearchParams({ hote });
    if (gels) q.set("gels", String(gels));
    if (theme) q.set("theme", theme);
    return appelCarte<{
      adresse: string;
      reseau: { sorte: string; origines: string[] };
      rust: EtatRust | null;
      /** Le plugin dont elle vient ; `null` : aucun. */
      plugin: PluginDeCarte | null;
    }>(routeCarte(projet, carte, `/adresse?${q}`));
  },
  /** Où en est son module Rust (docs/rust.md) ; `null` : elle n'en a pas. */
  rust: (projet: string, carte: string) => appelCarte<EtatRust | null>(routeCarte(projet, carte, "/rust"), undefined, "GET"),
  /** Compile encore son module, après un échec. */
  recompiler: (projet: string, carte: string) => appelCarte<EtatRust | null>(routeCarte(projet, carte, "/rust"), {}),
  /** Des crates connues, à permettre dans les réglages. */
  crates: () => appelCarte<CrateConnue[]>("/api/rust/crates", undefined, "GET"),
  /** Celles que permet ce projet. */
  cratesPermises: (projet: string) =>
    appelCarte<string[]>(`/api/projects/${encodeURIComponent(projet)}/rust/crates`, undefined, "GET"),
  erreur: (projet: string, carte: string, erreur: unknown) =>
    appelCarte<void>(routeCarte(projet, carte, "/erreurs"), erreur),
  modifier: (projet: string, carte: string, element: string, champs: Record<string, unknown>) =>
    appelCarte<void>(routeCarte(projet, carte, "/modifier"), { element, champs }),
  demander: (projet: string, carte: string, question: string, agent?: string) =>
    appelCarte<void>(routeCarte(projet, carte, "/demander"), { question, agent }),
  /** `binome.memoire.retenir` : l'id de la note gardée. */
  retenir: (projet: string, carte: string, note: { titre: string; texte: string; id?: string }) =>
    appelCarte<{ id: string }>(routeCarte(projet, carte, "/retenir"), note),
  versions: (projet: string, carte: string) => appelCarte<VersionCarte[]>(routeCarte(projet, carte, "/versions")),
  version: (projet: string, carte: string, n: number) =>
    appelCarte<CodeVersion>(routeCarte(projet, carte, `/versions/${n}`)),
  retour: (projet: string, carte: string, n: number, nom: string) =>
    appelCarte<void>(routeCarte(projet, carte, `/versions/${n}/retour`), { nom }),
  /** `binome.emettre` : le moteur publie l'événement et le rend. */
  emettre: (projet: string, carte: string, sujet: string, donnees: unknown, portee?: string) =>
    appelCarte<unknown>(routeCarte(projet, carte, "/emettre"), { sujet, donnees, portee }),
  /** `binome.ecouter` : la dernière valeur du sujet que la carte voit, ou `null`. */
  ecouter: (projet: string, carte: string, sujet: string) =>
    appelCarte<{ derniere: unknown }>(routeCarte(projet, carte, `/ecouter?${new URLSearchParams({ sujet })}`)).then(
      (r) => r.derniere,
    ),
  /** `binome.historique` : les derniers événements du sujet, le plus ancien d'abord. */
  historique: (projet: string, carte: string, sujet: string, nombre: number) =>
    appelCarte<{ historique: unknown[] }>(
      routeCarte(projet, carte, `/ecouter?${new URLSearchParams({ sujet, historique: String(nombre) })}`),
    ).then((r) => r.historique),
  /** `binome.appeler` : la réponse d'une autre carte. */
  appeler: (projet: string, carte: string, sujet: string, donnees: unknown, options: { delai?: number; portee?: string }) =>
    appelCarte<{ donnees: unknown }>(routeCarte(projet, carte, "/appeler"), { sujet, donnees, ...options }).then(
      (r) => r.donnees,
    ),
  /** `binome.backend.appeler` : la réponse du back-end de la carte. */
  appelerBackend: (projet: string, carte: string, nom: string, donnees: unknown, delai?: number) =>
    appelCarte<{ donnees: unknown }>(routeCarte(projet, carte, "/backend/appeler"), { nom, donnees, delai }).then(
      (r) => r.donnees,
    ),
  /** Où en est son back-end, et ce qu'il affiche (docs/back-end.md). */
  backend: (projet: string, carte: string) =>
    appelCarte<VueBackend>(routeCarte(projet, carte, "/backend"), undefined, "GET"),
  /** `vue` : la carte est affichée. */
  gesteBackend: (projet: string, carte: string, geste: "vue" | "relancer" | "arreter") =>
    appelCarte<VueBackend>(routeCarte(projet, carte, "/backend"), { geste }),
  /** `binome.repondre` : la réponse de la carte à une question. */
  repondre: (projet: string, carte: string, appel: number, reponse: { donnees: unknown } | { erreur: string }) =>
    appelCarte<void>(routeCarte(projet, carte, "/repondre"), { appel, ...reponse }),
  /** `binome.fichiers` : lire, l'adresse, lister, l'expression d'un motif (docs/cartes.md § 14). */
  fichiers: (projet: string, carte: string, op: string, q: Record<string, string>) =>
    appelCarte<unknown>(routeCarte(projet, carte, `/fichiers/${op}?${new URLSearchParams(q)}`)),
  /** Les fichiers à proposer à un paramètre de la carte (docs/modeles.md § 5). */
  proposerFichiers: (projet: string, carte: string, motif: string) =>
    appelCarte<{ fichiers: string[] }>(routeCarte(projet, carte, `/fichiers/proposer?${new URLSearchParams({ motif })}`)),
  /** `binome.fichiers.ecrire` : le moteur demande l'accord de l'humain. */
  ecrireFichier: (projet: string, carte: string, corps: { chemin: string; texte?: string; base64?: string }) =>
    appelCarte<void>(routeCarte(projet, carte, "/fichiers/ecrire"), corps),
  /** `binome.documents.deposer` : le corps est le document ; rend sa référence. */
  deposerDocument: async (projet: string, carte: string, contenu: Blob, nom: string, type: string) => {
    const q = new URLSearchParams({ nom, type });
    const res = await fetch(routeCarte(projet, carte, `/documents/deposer?${q}`), {
      method: "POST",
      headers: { ...entetes() },
      body: contenu,
    });
    const texte = await res.text();
    if (!res.ok) throw new Error(texte || tr("Erreur {status}", { status: res.status }));
    return JSON.parse(texte) as unknown;
  },
  /** `binome.documents.url` : l'adresse d'un document pour cette carte. */
  urlDocument: (projet: string, carte: string, reference: { document: string; nom: string; type: string }) =>
    appelCarte<unknown>(routeCarte(projet, carte, `/documents/url?${new URLSearchParams(reference)}`), undefined, "GET"),
  /** Le moteur vérifie et normalise un manifeste. */
  verifierManifeste: (manifeste: unknown) =>
    appelCarte<{ manifeste: Record<string, string[]> }>("/api/cartes/manifeste", { manifeste }),
};

const routeModeles = (projet: string, reste = "") => `/api/projects/${encodeURIComponent(projet)}/modeles${reste}`;
const routeModele = (projet: string, m: { niveau: string; id: string }, reste = "") =>
  routeModeles(projet, `/${m.niveau}/${encodeURIComponent(m.id)}${reste}`);

/** Les modèles de cartes et de canevas (docs/modeles.md). */
export const modelesApi = {
  lister: (projet: string) => appelCarte<ModeleInfo[]>(routeModeles(projet)),
  /** Garde une carte comme modèle du projet ou commun. */
  enregistrer: (projet: string, d: { carte: string; nom: string; description: string; niveau: string }) =>
    appelCarte<{ id: string; version: number }>(routeModeles(projet), d),
  effacer: (projet: string, m: { niveau: string; id: string }) =>
    appelCarte<void>(routeModele(projet, m), undefined, "DELETE"),
  /** Pose une copie, réglée et nommée au besoin ; rend les ids des éléments posés. */
  poser: (
    projet: string,
    m: { niveau: string; id: string },
    place: { canevas: string; x: number; y: number; parametres?: Record<string, unknown>; titre?: string },
  ) =>
    appelCarte<{ elements: string[] }>(routeModele(projet, m, "/poser"), place),
  /** Change les paramètres d'une carte ; `maj` : passe aussi à la dernière version du modèle. */
  regler: (projet: string, carte: string, d: { parametres?: Record<string, unknown>; maj?: boolean }) =>
    appelCarte<void>(routeCarte(projet, carte, "/modele"), d),
};

const routeRecettes = (projet: string, nom = "", reste = "") =>
  `/api/projects/${encodeURIComponent(projet)}/recettes${nom && `/${encodeURIComponent(nom)}`}${reste}`;

const routeFlux = (projet: string, reste: string) => `/api/projects/${encodeURIComponent(projet)}/flux${reste}`;
type Lancee = Promise<{ execution: string }>;

/** Les flux de travail (docs/flux.md § 9). Les dessiner passe par le document. */
export const fluxApi = {
  /** Ce qui ne va pas, et où le moteur rangerait les étapes. */
  verifier: (projet: string, flux: Flux) =>
    appelCarte<{ problemes: Probleme[]; places: Record<string, [number, number]> }>(routeFlux(projet, "/verifier"), flux),
  /** `pas` : le flux attend avant chaque étape. */
  lancer: (projet: string, flux: string, entree: unknown, pas = false): Lancee =>
    appelCarte(routeFlux(projet, `/${flux}/lancer`), pas ? { entree, pas } : { entree }),
  /** Lance un flux au nom d'une carte, qui doit y avoir droit. */
  deCarte: (projet: string, carte: string, nom: string, entree: unknown): Lancee =>
    appelCarte(routeCarte(projet, carte, "/flux"), { nom, entree }),
  /** Une recherche depuis sa carte ; `web` : l'humain laisse ses chercheurs lire
   * le web sans demander chaque site (docs/recherche.md § 3). */
  rechercher: (projet: string, carte: string, nom: string, entree: unknown, web: boolean): Lancee =>
    appelCarte(routeCarte(projet, carte, "/flux"), { nom, entree, web }),
  /** Exécute une seule étape, avec des valeurs d'exemple. */
  essayer: (projet: string, flux: string, etape: string, exemple: { entree: unknown; precedent: unknown; etapes: Record<string, unknown> }): Lancee =>
    appelCarte(routeFlux(projet, `/${flux}/etapes/${etape}/essayer`), exemple),
  valider: (projet: string, flux: string, humain: Actor) => appelCarte<void>(routeFlux(projet, `/${flux}/valider`), humain),
  executions: (projet: string, flux?: string) =>
    appelCarte<Recit[]>(routeFlux(projet, `/executions${flux ? `?flux=${flux}` : ""}`), undefined, "GET"),
  /** Une exécution avec toutes ses valeurs. */
  recit: (projet: string, execution: string) => appelCarte<Recit>(routeFlux(projet, `/executions/${execution}`), undefined, "GET"),
  arreter: (projet: string, execution: string) => appelCarte<void>(routeFlux(projet, `/executions/${execution}/arreter`), {}),
  /** Rejoue avec la même entrée : du début ou `depuis` une étape. `effets` :
   * les étapes qui agissent se refont aussi. */
  relancer: (projet: string, execution: string, voulu: { depuis?: string; effets: boolean; pas: boolean }): Lancee =>
    appelCarte(routeFlux(projet, `/executions/${execution}/relancer`), voulu),
  /** Fait partir une étape prête ; `tout` : le reste ne s'arrête plus. */
  avancer: (projet: string, execution: string, voulu: { etape: string } | { tout: true }) =>
    appelCarte<void>(routeFlux(projet, `/executions/${execution}/avancer`), voulu),
  repondre: (projet: string, execution: string, etape: string, valeur: unknown) =>
    appelCarte<void>(routeFlux(projet, `/executions/${execution}/repondre`), { etape, valeur }),
  /** L'adresse secrète qui lance ce flux de l'extérieur ; `null` : aucune. */
  adresse: (projet: string, flux: string) => appelCarte<AdresseFlux | null>(routeFlux(projet, `/${flux}/adresse`), undefined, "GET"),
  /** Une nouvelle adresse ; l'ancienne ne vaut plus rien. */
  creerAdresse: (projet: string, flux: string) => appelCarte<AdresseNeuve>(routeFlux(projet, `/${flux}/adresse`), {}),
  retirerAdresse: (projet: string, flux: string) => appelCarte<void>(routeFlux(projet, `/${flux}/adresse`), undefined, "DELETE"),
  /** Les versions d'un flux, la plus récente d'abord. */
  versions: (projet: string, flux: string) => appelCarte<VersionFlux[]>(routeFlux(projet, `/${flux}/versions`), undefined, "GET"),
  /** Le flux tel qu'il était, et ce qui a changé depuis. */
  version: (projet: string, flux: string, n: number) => appelCarte<VersionVue>(routeFlux(projet, `/${flux}/versions/${n}`), undefined, "GET"),
  revenir: (projet: string, flux: string, n: number, humain: Actor) =>
    appelCarte<void>(routeFlux(projet, `/${flux}/versions/${n}/retour`), humain),
  /** Ce qu'on peut copier dans ce projet : ses modèles, les communs, les livrés. */
  modeles: (projet: string) => appelCarte<ModeleFlux[]>(routeFlux(projet, "/modeles"), undefined, "GET"),
  /** Fait d'un flux un modèle ; `modeles.effacer` l'oublie. */
  garder: (projet: string, flux: string, niveau: "projet" | "commun") =>
    appelCarte<{ id: string; version: number }>(routeFlux(projet, "/modeles"), { flux, niveau }),
};

/** Quand l'adresse d'un flux a été créée, et appelée (docs/flux.md § 4). */
export interface AdresseFlux {
  cree: string;
  dernier: string | null;
}
/** Une adresse qui vient de naître : son secret n'est donné qu'ici. */
export interface AdresseNeuve extends AdresseFlux {
  adresses: string[];
}

/** Une version d'un flux (docs/flux.md § 7). */
export interface VersionFlux {
  n: number;
  at: string;
  actorId: string;
  actorName: string;
  agent: boolean;
  summary: string;
  aValider: boolean;
}
export interface VersionVue {
  version: VersionFlux;
  flux: Flux;
  ecarts: { quoi: string; avant?: string; apres?: string }[];
}

/** Un flux à copier dans un projet (docs/flux.md § 2). */
export interface ModeleFlux {
  niveau: ModeleInfo["niveau"];
  id: string;
  version: number;
  flux: Flux;
}

async function texteDe(route: string, options: RequestInit = {}): Promise<string> {
  const res = await fetch(route, { ...options, headers: { ...entetes() } });
  const texte = await res.text();
  if (!res.ok) throw new Error(texte || tr("Erreur {status}", { status: res.status }));
  return texte;
}

/** Les recettes du projet et son aperçu (docs/apercu.md). */
export const recettesApi = {
  lister: (projet: string) => appelCarte<TableauRecettes>(routeRecettes(projet)),
  /** Écrit les recettes proposées d'après les fichiers du projet, ou de quoi
   * montrer l'application d'un sous-dossier. */
  proposer: (projet: string, dossier?: string) => appelCarte<void>(routeRecettes(projet, "", "/proposer"), { dossier }),
  /** La commande que l'humain donne pour montrer son application. */
  definir: (projet: string, nom: string, recette: Commande) =>
    appelCarte<void>(routeRecettes(projet, nom), recette, "PUT"),
  /** L'image de l'aperçu, à joindre à un avis. */
  capture: async (projet: string, nom: string, taille: Taille) => {
    const res = await fetch(routeRecettes(projet, nom, `/capture?taille=${taille}`), {
      method: "POST",
      headers: { ...entetes() },
    });
    if (!res.ok) throw new Error((await res.text()) || tr("Erreur {status}", { status: res.status }));
    return res.blob();
  },
  lancer: (projet: string, nom: string) => appelCarte<void>(routeRecettes(projet, nom, "/lancer"), {}),
  arreter: (projet: string, nom: string) => appelCarte<void>(routeRecettes(projet, nom, "/arreter"), {}),
  journal: (projet: string, nom: string) => texteDe(routeRecettes(projet, nom, "/journal")),
  /** Les services d'un fichier Compose (docs/services.md). */
  services: (projet: string, nom: string) => appelCarte<EtatServices>(routeRecettes(projet, nom, "/services")),
  journalService: (projet: string, nom: string, service: string) =>
    texteDe(routeRecettes(projet, nom, `/services/${encodeURIComponent(service)}/journal`)),
  /** Remet les données d'essai à zéro ; rend ce qui a été fait. */
  donnees: (projet: string, nom: string) => texteDe(routeRecettes(projet, nom, "/donnees"), { method: "POST" }),
};

const routeApercus = (projet: string, reste: string) => `/api/projects/${encodeURIComponent(projet)}/apercus/${reste}`;

/** Les versions montrées et leurs tests (docs/apercu.md § 6). */
export const apercusApi = {
  /** Lance, ou relance, les tests complets de la dernière version. */
  tester: (projet: string, version: string) => appelCarte<void>(routeApercus(projet, `${version}/tester`), {}),
  arreter: (projet: string) => appelCarte<void>(routeApercus(projet, "tests/arreter"), {}),
  /** Les tests retirés ou changés de cette version sont voulus. */
  accepter: (projet: string, version: string) => appelCarte<void>(routeApercus(projet, `${version}/accepter`), {}),
  /** Glisse de petits défauts dans la copie, pour voir si les tests les attrapent. */
  eprouver: (projet: string, version: string) => appelCarte<void>(routeApercus(projet, `${version}/eprouver`), {}),
  /** Ce que valent les tests, dans le temps (docs/qualite.md). */
  qualite: (projet: string) => call<Qualite>(`/api/projects/${encodeURIComponent(projet)}/qualite`),
  journal: (projet: string, version: string) => texteDe(routeApercus(projet, `${version}/journal`)),
  image: (projet: string, version: string) => `${routeApercus(projet, `${version}/image`)}?token=${sessionToken()}`,
};

/** Où poser la carte d'un fichier déposé ; sans canevas, la copie seule. */
export interface PlaceDepot {
  canevas: string;
  x: number;
  y: number;
}

/** Copie un fichier (glissé dans le canevas ou collé) dans le dossier de
 * travail ; avec une place, une carte le montre (docs/cartes.md § 14). */
async function deposer(projet: string, fichier: Blob, nom: string, place?: PlaceDepot) {
  const q = new URLSearchParams({ nom });
  if (place) {
    q.set("canevas", place.canevas);
    q.set("x", String(Math.round(place.x)));
    q.set("y", String(Math.round(place.y)));
  }
  const res = await fetch(`/api/projects/${encodeURIComponent(projet)}/fichiers/deposer?${q}`, {
    method: "POST",
    headers: { ...entetes() },
    body: fichier,
  });
  const texte = await res.text();
  if (!res.ok) throw new Error(texte || tr("Erreur {status}", { status: res.status }));
  return JSON.parse(texte) as { chemin: string; carte: string | null };
}

/** Ce que le compositeur doit savoir des images (docs/captures.md). */
export interface ReglagesImages {
  maxMb: number;
  maxCount: number;
  clipSeconds: number;
  clipFrames: number;
  shortcut: string;
}

async function appelImages(projet: string, reste: string, init: RequestInit = {}): Promise<Response> {
  const res = await fetch(`/api/projects/${encodeURIComponent(projet)}/${reste}`, {
    ...init,
    headers: { ...entetes() },
  });
  if (!res.ok) throw new Error((await res.text()) || tr("Erreur {status}", { status: res.status }));
  return res;
}

/** Les images jointes, et les captures de `binome capture` en attente. */
export const imagesApi = {
  reglages: async (projet: string): Promise<ReglagesImages> => (await appelImages(projet, "images")).json(),
  ajouter: async (projet: string, image: Blob, nom: string): Promise<ImageRef> =>
    (await appelImages(projet, `images?${new URLSearchParams({ nom })}`, { method: "POST", body: image })).json(),
  lire: async (projet: string, id: string): Promise<Blob> =>
    (await appelImages(projet, `images/${encodeURIComponent(id)}`)).blob(),
  lireCapture: async (projet: string, id: string): Promise<Blob> =>
    (await appelImages(projet, `captures/${encodeURIComponent(id)}`)).blob(),
  retirerCapture: (projet: string, id: string): Promise<unknown> =>
    appelImages(projet, `captures/${encodeURIComponent(id)}`, { method: "DELETE" }),
};

const routeTournoi = (projet: string, carte: string, reste = "") =>
  `/api/projects/${encodeURIComponent(projet)}/tournois/${encodeURIComponent(carte)}${reste}`;

/** Le mode tournoi (docs/tournoi.md). */
export const tournoiApi = {
  lancer: (projet: string, carte: string, p: Preparation) => appelCarte<void>(routeTournoi(projet, carte), p),
  arreter: (projet: string, carte: string) => appelCarte<void>(routeTournoi(projet, carte), undefined, "DELETE"),
  /** Met le travail d'un coureur dans le projet ; `sceau` : l'état qu'on a vu. */
  choisir: (projet: string, carte: string, coureur: string, sceau?: string) =>
    appelCarte<string[]>(routeTournoi(projet, carte, "/choisir"), { coureur, sceau }),
};

export const api = {
  tournoi: tournoiApi,
  carte: carteApi,
  images: imagesApi,
  modeles: modelesApi,
  recettes: recettesApi,
  apercus: apercusApi,
  flux: fluxApi,
  deposer,
  listProjects: () => call<ProjectInfo[]>("/api/projects"),
  createProject: (name: string) =>
    call<ProjectInfo>("/api/projects", { method: "POST", body: JSON.stringify({ name }) }),
  journal: (id: string, limit = 50) =>
    call<JournalEntry[]>(`/api/projects/${id}/journal?limit=${limit}`),
  harnesses: () => call<Discovery>("/api/harnesses"),
  diagnostic: () => call<Diagnostic>("/api/diagnostic"),
  notifications: () => {
    // Cet appareil ne sonne pas tant qu'il montre Binome (docs/sonner.md).
    const regarde = document.visibilityState === "visible" && document.hasFocus();
    return call<DuProjet[]>(`/api/notifications${sonnerieAllumee() ? `?regarde=${regarde}` : ""}`);
  },
  sonnerie: {
    etat: () => call<EtatSonnerie>("/api/sonnerie"),
    abonner: (a: AbonnementSonnerie) => call<void>("/api/sonnerie", { method: "PUT", body: JSON.stringify(a) }),
    desabonner: (adresse: string) => call<void>("/api/sonnerie", { method: "DELETE", body: JSON.stringify({ adresse }) }),
    essayer: (adresse: string) => call<void>("/api/sonnerie/essai", { method: "POST", body: JSON.stringify({ adresse }) }),
    /** L'écran s'éteint ou montre autre chose : la page n'attend pas de réponse. */
    partir: () => void call("/api/notifications?regarde=false", { keepalive: true }).catch(() => undefined),
  },
  /** Ce qui s'est passé depuis `depuis` (ISO), sans nos propres gestes. */
  resume: (id: string, depuis?: string) => {
    const { id: moi, name } = localActor();
    const q = new URLSearchParams({ moi, nom: name, ...(depuis && { depuis }) });
    return call<Resume>(`/api/projects/${id}/resume?${q}`);
  },
  scanHarnesses: () => call<void>("/api/harnesses/scan", { method: "POST" }),
  connectHarness: (id: string) => call<HarnessStatus>(`/api/harnesses/${id}/connect`, { method: "POST" }),
  /** Installer un harness et s'y connecter (docs/harness-serveur.md). */
  harness: {
    catalogue: () => call<Catalogue>("/api/harnesses/catalogue"),
    installer: (id: string) => call<void>(`/api/harnesses/${id}/installation`, { method: "POST" }),
    annuler: (id: string) => call<void>(`/api/harnesses/${id}/installation`, { method: "DELETE" }),
    connecter: (id: string, o: { voie: string } & TailleTerminal) =>
      call<void>(`/api/harnesses/${id}/connexion`, { method: "POST", body: JSON.stringify(o) }),
    fermer: (id: string) => call<void>(`/api/harnesses/${id}/connexion`, { method: "DELETE" }),
  },
  settings: () => call<Settings>("/api/settings"),
  /** La consigne que Binome donne d'office aux agents. */
  consigneAgents: () => call<{ texte: string }>("/api/consigne-agents").then((r) => r.texte),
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
  /** Met un agent en pause, ou l'en sort (docs/pannes.md). */
  pauserAgent: (project: string, agent: string, pause: boolean) =>
    call<void>(`/api/projects/${project}/agents/${agent}/pause`, { method: "POST", body: JSON.stringify({ pause }) }),
  /** Ce que coûtent les agents, leurs budgets et leurs abonnements (docs/couts.md). */
  couts: (project: string, periode: Periode) => call<Couts>(`/api/projects/${project}/couts?periode=${periode}`),
  /** Un agent sur un modèle de secours revient au sien. */
  premierModele: (project: string, agent: string) =>
    call<void>(`/api/projects/${project}/agents/${agent}/premier-modele`, { method: "POST" }),
  networkLists: () => call<NetworkCatalog>("/api/network-lists"),
  /** Secrets de l'application, et ceux du projet s'il est donné. */
  secrets: (project?: string) =>
    call<SecretsView>(project ? `/api/secrets?project=${encodeURIComponent(project)}` : "/api/secrets"),
  /** Déclare ou change un secret ; une valeur vide garde l'ancienne. */
  putSecret: (body: { project?: string; name: string; value?: string; agents?: string[] | null }) =>
    call<SecretsView>("/api/secrets", { method: "PUT", body: JSON.stringify(body) }),
  deleteSecret: (body: { project?: string; name: string }) =>
    call<SecretsView>("/api/secrets", { method: "DELETE", body: JSON.stringify(body) }),
  accords: (id: string) => call<Accord[]>(`/api/projects/${id}/approbations`),
  /** Oublie cet accord (tous ceux de l'agent, ou tous) ; rend ceux qui restent. */
  oublierAccords: (id: string, lesquels: { agent?: string; kind?: ApprovalKind; domain?: string }) =>
    call<Accord[]>(`/api/projects/${id}/approbations`, { method: "DELETE", body: JSON.stringify(lesquels) }),
  risques: (id: string) => call<Risque[]>(`/api/projects/${id}/risques`),
  audit: (id: string, filter: AuditFilter = {}) => call<AuditEntry[]>(`/api/projects/${id}/audit${auditQuery(filter)}`),
  /** Résumés de passation d'un agent, le plus récent d'abord. */
  handoffs: (id: string, agent: string) =>
    call<Handoff[]>(`/api/projects/${id}/handoffs?agent=${encodeURIComponent(agent)}`),
  /** Garde un instantané de l'agent, entre deux tours (docs/contexte.md). */
  instantane: (id: string, agent: string, fil: string) =>
    call<void>(`/api/projects/${id}/agents/${agent}/instantane?fil=${encodeURIComponent(fil)}`, { method: "POST" }),
  /** Repart d'un résumé gardé dans ce fil, avec le même agent ou un `nouveau`
   * (dans le principal) ; rend son nom. */
  repartir: (id: string, passation: string, nouveau: boolean, fil: string) =>
    call<{ agent: string }>(`/api/projects/${id}/handoffs/${passation}/repartir`, { method: "POST", body: JSON.stringify({ nouveau, fil }) }),
  deleteProject: (id: string, confirm: string) =>
    call<void>(`/api/projects/${id}`, { method: "DELETE", body: JSON.stringify({ confirm }) }),
  journalTechnique: () => call<JournalTechnique>("/api/journal-technique"),
  viderJournalTechnique: () => call<void>("/api/journal-technique", { method: "DELETE" }),
  exporterJournalTechnique: async (): Promise<string> => {
    const r = await fetch("/api/journal-technique/export", { headers: entetes() });
    if (!r.ok) throw new Error(`${r.status} ${await r.text()}`);
    return r.text();
  },
  connexion: () => call<Connexion>("/api/connexion"),
  misesAJour: () => call<MisesAJour>("/api/mises-a-jour"),
  verifierMisesAJour: () => call<MisesAJour>("/api/mises-a-jour/verifier", { method: "POST" }),
  choisirVersions: (harness: string, versions: Record<string, string>) =>
    call<MisesAJour>(`/api/mises-a-jour/harness/${harness}`, { method: "PUT", body: JSON.stringify({ versions }) }),
  place: () => call<Place>("/api/place"),
  nettoyer: (cle: string) => call<{ rendus: number }>("/api/place/nettoyer", { method: "POST", body: JSON.stringify({ cle }) }),
  sauvegardes: () => call<{ dossier: string; projets: ProjetSauvegarde[] }>("/api/sauvegardes"),
  sauvegarder: (id: string) => call<Sauvegarde>(`/api/projects/${id}/sauvegardes`, { method: "POST" }),
  restaurer: (id: string, nom: string) =>
    call<ProjectInfo>(`/api/sauvegardes/${id}/${nom}/restaurer`, { method: "POST" }),
  supprimerSauvegarde: (id: string, nom: string) => call<void>(`/api/sauvegardes/${id}/${nom}`, { method: "DELETE" }),
  /** Joint un serveur MCP une fois, depuis le PC : ses outils, ou la raison de l'échec. */
  essayerServeur: (serveur: ServeurMcp, projet?: string, signal?: AbortSignal) =>
    call<{ outils: { nom: string; description: string }[] }>("/api/serveurs-mcp/essai", {
      method: "POST",
      body: JSON.stringify({ serveur, projet }),
      signal,
    }),
  /** L'état de la voix, avec les réglages effectifs du projet s'il est donné. */
  voix: (projet?: string) =>
    call<VoiceStatus>(projet === undefined ? "/api/voix" : `/api/voix?projet=${encodeURIComponent(projet)}`),
  scanVoix: () => call<VoiceTool[]>("/api/voix/scan", { method: "POST" }),
  installModel: (id: string) => call<void>(`/api/voix/modeles/${encodeURIComponent(id)}`, { method: "POST" }),
  /** Annule le téléchargement en cours, sinon supprime le modèle. */
  removeModel: (id: string) => call<void>(`/api/voix/modeles/${encodeURIComponent(id)}`, { method: "DELETE" }),
  toggleTool: (id: string) => call<void>(`/api/voix/outils/${encodeURIComponent(id)}/basculer`, { method: "POST" }),
  /** Le flux SSE de la progression (le jeton passe dans l'adresse). */
  moi: () => call<Moi>("/api/moi"),
  acces: () => call<EtatAcces>("/api/acces"),
  reglerAcces: (r: AccesDistant) => call<EtatAcces>("/api/acces", { method: "PUT", body: JSON.stringify(r) }),
  codeAcces: (proprietaire: boolean) => call<CodeAcces>("/api/acces/code", { method: "POST", body: JSON.stringify({ proprietaire }) }),
  permettreAppareil: (id: string, droits: Partial<Pick<AppareilAssocie, "reglages" | "terminal" | "proprietaire">>) =>
    call<EtatAcces>(`/api/acces/appareils/${id}`, { method: "PUT", body: JSON.stringify(droits) }),
  /** Les terminaux de l'humain (docs/terminal.md). */
  terminal: {
    lieux: (projet: string, carte: string) => call<Lieux>(`/api/projects/${projet}/terminal/${carte}`),
    ouvrir: (projet: string, carte: string, o: { lieu: Lieu; accord: boolean } & TailleTerminal) =>
      call<void>(`/api/projects/${projet}/terminal/${carte}`, { method: "POST", body: JSON.stringify(o) }),
    fermer: (projet: string, carte: string) => call<void>(`/api/projects/${projet}/terminal/${carte}`, { method: "DELETE" }),
  },
  retirerAppareil: (id: string) => call<EtatAcces>(`/api/acces/appareils/${id}`, { method: "DELETE" }),
  /** Les machines reliées (docs/connecteur.md). */
  machines: () => call<EtatMachines>("/api/machines"),
  codeMachine: (worker: boolean) => call<CodeMachine>("/api/machines/code", { method: "POST", body: JSON.stringify({ worker }) }),
  eteindreMachine: (id: string, forcer: boolean) => call<EtatMachines>(`/api/machines/${id}/arret`, { method: "POST", body: JSON.stringify({ forcer }) }),
  garderMachine: (id: string) => call<EtatMachines>(`/api/machines/${id}/arret`, { method: "DELETE" }),
  retirerMachine: (id: string) => call<EtatMachines>(`/api/machines/${id}`, { method: "DELETE" }),
  /** Les services reliés (docs/services-relies.md). */
  servicesRelies: () => call<ServicesRelies>("/api/services"),
  /** Rend la page du service où donner son accord. */
  relierService: (id: string, v: LiaisonVoulue) =>
    call<{ page: string }>(`/api/services/${encodeURIComponent(id)}/relier`, { method: "POST", body: JSON.stringify(v) }),
  abandonnerService: (id: string) => call<ServicesRelies>(`/api/services/${id}/relier`, { method: "DELETE" }),
  collerRetour: (adresse: string) => call<ServicesRelies>("/api/services/coller", { method: "POST", body: JSON.stringify({ adresse }) }),
  delierService: (id: string) => call<ServicesRelies>(`/api/services/${id}`, { method: "DELETE" }),
  progressUrl: () => `/api/voix/modeles/progression?token=${sessionToken()}`,
  /** Transcrit un enregistrement WAV ; le texte revient sans être envoyé. */
  transcribe: async (wav: ArrayBuffer, projet?: string): Promise<Transcript> => {
    const path = projet === undefined ? "/api/voix/transcrire" : `/api/voix/transcrire?projet=${encodeURIComponent(projet)}`;
    const res = await fetch(path, {
      method: "POST",
      headers: { "content-type": "audio/wav", ...entetes() },
      body: wav,
    });
    if (!res.ok) throw new Error(`${res.status} ${await res.text()}`);
    return res.json() as Promise<Transcript>;
  },
  /** Le son (WAV) d'une phrase lue à voix haute. */
  lireVoix: async (p: PhraseALire, signal?: AbortSignal): Promise<ArrayBuffer> => {
    const res = await fetch("/api/voix/lire", {
      method: "POST",
      headers: { "content-type": "application/json", ...entetes() },
      body: JSON.stringify(p),
      signal,
    });
    if (!res.ok) throw new Error(`${res.status} ${await res.text()}`);
    return res.arrayBuffer();
  },
};

/** Les paramètres d'un filtre du journal d'audit, sans les champs vides. */
export function auditQuery(f: AuditFilter): string {
  const p = new URLSearchParams();
  if (f.agent) p.set("agent", f.agent);
  if (f.kind) p.set("kind", f.kind);
  if (f.q?.trim()) p.set("q", f.q.trim());
  if (f.before !== undefined) p.set("before", String(f.before));
  if (f.limit !== undefined) p.set("limit", String(f.limit));
  const q = p.toString();
  return q ? `?${q}` : "";
}

export function wsUrl(projectId: string, loc: Pick<Location, "protocol" | "host"> = location): string {
  const proto = loc.protocol === "https:" ? "wss" : "ws";
  return `${proto}://${loc.host}/ws/projects/${projectId}?token=${sessionToken()}`;
}

export { actorColor } from "./couleurs";
