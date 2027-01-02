// Réglages à trois niveaux : l'application donne la valeur, le projet la
// remplace ou hérite, l'agent la remplace ou hérite du projet. Miroir de
// `binome_store::heritage` (voir docs/securite.md).

import type { ApprovalKind, ApprovalMode, AuteurGit, ExplainLevel, Overrides, ProjectAgent, ProjectInfo, ProjectOptions, ProjectSettingsBody, Secours, Settings } from "./api";
import { MODES_RESEAU_CARTES } from "./cartes/droits";
import type { Budget } from "./equipe";
import { MODES_NAVIGATEUR, MODES_RESEAU } from "./reseau";
import { CONTAINER_CHOICES } from "./settings";
import { region, tr } from "./langues/langue";

export type Niveau = "application" | "projet" | "agent";

/** La valeur effective et son niveau : celle de l'agent s'il la remplace,
 * sinon celle du projet, sinon celle de l'application. `null` ou absent : hérité. */
export function herite<T>(app: T, projet?: T | null, agent?: T | null): { valeur: T; source: Niveau } {
  if (agent != null) return { valeur: agent, source: "agent" };
  if (projet != null) return { valeur: projet, source: "projet" };
  return { valeur: app, source: "application" };
}

/** Clé d'un réglage : un champ, ou `approvals.<catégorie>`. */
export type Cle =
  | "containers"
  | "relayLimit"
  | "cpus"
  | "memory"
  | `approvals.${ApprovalKind}`
  | "network"
  | "networkLists"
  | "networkAllow"
  | "networkBlock"
  | "browser"
  | "graphicApps"
  | "nestedPodman"
  | "projectContainer"
  | "strongBarrier"
  | "kvm"
  | "gitIdentity"
  | "terminalPc"
  | "codeDiagnostics"
  | "toolsOff"
  | "commandBlock"
  | "commandAsk"
  | "contextMax"
  | "compactAt"
  | "observationDelay"
  | "busRate"
  | "agentGuidance"
  | "workspace"
  | "harnessRestarts"
  | "budget"
  | "economyAt"
  | "economyResume"
  | "modelFallback"
  | "fallbackReturn"
  | "voiceEngine"
  | "voiceModel"
  | "voiceLanguage"
  | "voiceAutoSend"
  | "voicePause"
  | "voiceDelay"
  | "voiceCondenser"
  | "voiceBusy"
  | "voiceSensitivity"
  | "speech"
  | "speechVoice"
  | "speechSpeed"
  | "speechLanguage"
  | "voiceReply"
  | "cardNetwork"
  | "cardHistory"
  | "codeHistory"
  | "reserveMinutes"
  | "dropFolder"
  | "knowledge"
  | "knowledgeModel"
  | "knowledgeExclude"
  | "knowledgeCitations"
  | "agentMemory"
  | "explainLevel"
  | "tryFirst"
  | "confidenceBadge"
  | "projectOptions"
  | "methods"
  | "projectMethods"
  | "sharedMethods"
  | "backupEvery"
  | "backupFiles"
  | "imageMaxMb"
  | "imageMaxCount"
  | "clipSeconds"
  | "clipFrames"
  | "previewFirst"
  | "previewTests"
  | "previewPending"
  | "testsGuard"
  | "defectMinutes"
  | "flowLimit"
  | "flowStepMinutes"
  | "flowMinutes"
  | "flowDepth"
  | "flowHistory"
  | "flowVersions"
  | "rustCrates"
  | "rustCacheMb";

export type Valeur = string | number | boolean | string[] | Secours[] | Budget | AuteurGit;

/** Un réglage tel que l'interface le présente. */
export interface Reglage {
  cle: Cle;
  libelle: string;
  /** Existe au niveau de l'agent. */
  agent: boolean;
  /** Liste de choix, champ numérique (`nombre`), limite, listes réseau à
   * cocher, domaines à saisir, nombre qu'on laisse vide pour hériter
   * (`facultatif`), case à cocher, modèle de la voix ou condenseur (la liste
   * vient du moteur), texte libre (vérifié par le moteur), durée gardée en
   * millisecondes et montrée en secondes (`secondes`), long texte que Binome
   * fournit d'office (`consigne`), ou motifs de fichiers, un par ligne (`motifs`),
   * liste de modèles (`secours`), plafonds de dépense (`budget`), familles
   * d'outils à cocher (`familles`), motifs de commandes (`commandes`) ou voix
   * de ce PC (`voix`), auteur des commits (`identite`). */
  sorte: "choix" | "nombre" | "limite" | "listes" | "domaines" | "facultatif" | "case" | "modele" | "voix" | "condenseur" | "texte" | "secondes" | "consigne" | "motifs" | "secours" | "budget" | "familles" | "commandes" | "crates" | "identite";
  choix?: { valeur: string; libelle: string }[];
  /** Minimum d'un nombre ou d'une limite. */
  min?: number;
  /** Maximum d'un nombre. */
  max?: number;
}

export const MODES_APPROBATION: { valeur: ApprovalMode; libelle: string }[] = [
  { valeur: "ask", libelle: tr("demander à chaque fois") },
  { valeur: "first", libelle: tr("demander la première fois") },
  { valeur: "auto", libelle: tr("automatique") },
];

export const MODES_OPTIONS: { valeur: ProjectOptions; libelle: string }[] = [
  { valeur: "demander", libelle: tr("demander à chaque fois") },
  { valeur: "autoriser", libelle: tr("automatique") },
  { valeur: "refuser", libelle: tr("refuser") },
];

/** Ce qu'un agent dit de ses choix (docs/apprentissage.md § 1). */
export const EXPLICATIONS: { valeur: ExplainLevel; libelle: string }[] = [
  { valeur: "off", libelle: tr("éteintes") },
  { valeur: "short", libelle: tr("une phrase par choix") },
  { valeur: "detailed", libelle: tr("détaillées : raison, autre option, prix") },
  { valeur: "beginner", libelle: tr("pas à pas, pour débuter") },
];

export const MOTEURS_VOIX = [
  { valeur: "binome", libelle: tr("par Binome, sur ce PC") },
  { valeur: "tool", libelle: tr("par l'outil de dictée du PC") },
  { valeur: "off", libelle: tr("pas de micro") },
];

/** Quand un message se lit à voix haute (docs/lecture.md). */
export const LECTURES = [
  { valeur: "button", libelle: tr("au bouton « Lire »") },
  { valeur: "auto", libelle: tr("dès que l'agent me répond") },
  { valeur: "off", libelle: tr("jamais, sans bouton") },
];

export const PENDANT_LE_TRAVAIL = [
  { valeur: "wait", libelle: tr("attendre la fin de son tour") },
  { valeur: "interrupt", libelle: tr("l'interrompre") },
];

export const SENSIBILITES = [
  { valeur: "low", libelle: tr("faible (lieu bruyant)") },
  { valeur: "normal", libelle: tr("normale") },
  { valeur: "high", libelle: tr("forte (voix basse)") },
];

/** Langues de la dictée : `auto`, puis les plus courantes (Whisper en connaît
 * une centaine, Parakeet les reconnaît seul). */
export const LANGUES = [
  { valeur: "auto", libelle: tr("détectée") },
  { valeur: "fr", libelle: tr("français") },
  { valeur: "en", libelle: tr("anglais") },
  { valeur: "de", libelle: tr("allemand") },
  { valeur: "es", libelle: tr("espagnol") },
  { valeur: "it", libelle: tr("italien") },
  { valeur: "pt", libelle: tr("portugais") },
  { valeur: "nl", libelle: tr("néerlandais") },
  { valeur: "pl", libelle: tr("polonais") },
  { valeur: "uk", libelle: tr("ukrainien") },
  { valeur: "ru", libelle: tr("russe") },
  { valeur: "ar", libelle: tr("arabe") },
  { valeur: "zh", libelle: tr("chinois") },
  { valeur: "ja", libelle: tr("japonais") },
];

export const RECHERCHES = [
  { valeur: "on", libelle: tr("allumée") },
  { valeur: "off", libelle: tr("éteinte, index effacé") },
];

export const RECHERCHES_PAR_LE_SENS = [
  { valeur: "auto", libelle: tr("avec le modèle installé") },
  { valeur: "off", libelle: tr("éteinte, par mots seulement") },
];

/** Quand partent les tests complets d'une version montrée (docs/apercu.md § 6). */
export const DEPARTS_TESTS = [
  { valeur: "now", libelle: tr("dès qu'elle est montrée") },
  { valeur: "after", libelle: tr("quand je l'ai trouvée bonne") },
  { valeur: "off", libelle: tr("jamais") },
];

/** Où s'ouvre une application à fenêtre (docs/apercu.md § 4). */
export const APPLIS_GRAPHIQUES = [
  { valeur: "card", libelle: tr("dans la carte Aperçu") },
  { valeur: "desktop", libelle: tr("sur ton bureau (Wayland, son, processeur graphique)") },
  { valeur: "desktopX11", libelle: tr("sur ton bureau, X11 compris (elle peut observer tes autres fenêtres)") },
];

/** Où travaillent les agents (docs/partage-fils.md, docs/copies.md). */
export const DOSSIERS_DE_TRAVAIL = [
  { valeur: "shared", libelle: tr("Un dossier par fil, réuni à chaque étape") },
  { valeur: "project", libelle: tr("Tous dans le dossier du projet") },
  { valeur: "copy", libelle: tr("Une copie à relire") },
];

// Stryker disable next-line StringLiteral: un texte d'aide, sans effet
export const AIDE_DOSSIERS = tr("Avec un dossier par fil, le travail entre dans le projet à la fin de chaque tour ; le fil principal y écrit directement. Avec une copie, il attend ton accord dans la carte Code.");

const CONTENEURS = CONTAINER_CHOICES.map((c) => ({ valeur: c.value, libelle: c.label }));

const APPROBATIONS: { kind: ApprovalKind; libelle: string }[] = [
  { kind: "permission", libelle: tr("Approbation : demandes du harness") },
  { kind: "delete", libelle: tr("Approbation : suppressions") },
  { kind: "commit", libelle: tr("Approbation : commits Git") },
  { kind: "push", libelle: tr("Approbation : push Git") },
  { kind: "pull", libelle: tr("Approbation : récupérations Git") },
  { kind: "network", libelle: tr("Approbation : accès réseau nouveau") },
  { kind: "flow", libelle: tr("Approbation : flux créés par un agent") },
  { kind: "card", libelle: tr("Approbation : écritures des cartes") },
  { kind: "merge", libelle: tr("Approbation : travail rendu depuis une copie") },
  { kind: "backend", libelle: tr("Approbation : droits du back-end d'une carte") },
  { kind: "image", libelle: tr("Approbation : image demandée à un service") },
];

export const REGLAGES: Reglage[] = [
  { cle: "agentGuidance", libelle: tr("Consigne des agents"), agent: true, sorte: "consigne" },
  { cle: "workspace", libelle: tr("Dossier de travail des agents"), agent: true, sorte: "choix", choix: DOSSIERS_DE_TRAVAIL },
  { cle: "reserveMinutes", libelle: tr("Fichier réservé : se libère après (minutes sans nouvelles de l'agent, 0 : jamais)"), agent: false, sorte: "nombre", min: 0 },
  { cle: "harnessRestarts", libelle: tr("Relances d'un harness qui plante"), agent: true, sorte: "nombre", min: 0 },
  { cle: "modelFallback", libelle: tr("Modèles de secours"), agent: true, sorte: "secours" },
  { cle: "fallbackReturn", libelle: tr("Retour au premier modèle (minutes, 0 : à la demande)"), agent: true, sorte: "nombre", min: 0 },
  { cle: "budget", libelle: tr("Budget"), agent: true, sorte: "budget" },
  { cle: "economyAt", libelle: tr("Mode économie à partir de (% de l'abonnement, 0 : jamais)"), agent: true, sorte: "nombre", min: 0 },
  { cle: "economyResume", libelle: tr("Reprendre seul au renouvellement de l'abonnement"), agent: true, sorte: "case" },
  { cle: "containers", libelle: tr("Conteneurs"), agent: true, sorte: "choix", choix: CONTENEURS },
  { cle: "relayLimit", libelle: tr("Échanges entre agents avant pause"), agent: false, sorte: "nombre", min: 1 },
  { cle: "cpus", libelle: tr("Processeurs par conteneur"), agent: true, sorte: "limite", min: 1 },
  { cle: "memory", libelle: tr("Mémoire par conteneur (Mo)"), agent: true, sorte: "limite", min: 64 },
  ...APPROBATIONS.map(
    (a): Reglage => ({ cle: `approvals.${a.kind}`, libelle: a.libelle, agent: true, sorte: "choix", choix: MODES_APPROBATION }),
  ),
  { cle: "projectOptions", libelle: tr("Approbation : options ajoutées au projet"), agent: true, sorte: "choix", choix: MODES_OPTIONS },
  { cle: "projectMethods", libelle: tr("Approbation : méthodes du projet"), agent: true, sorte: "choix", choix: MODES_OPTIONS },
  { cle: "sharedMethods", libelle: tr("Approbation : méthodes de tous les projets"), agent: true, sorte: "choix", choix: MODES_OPTIONS },
  { cle: "toolsOff", libelle: tr("Outils de Binome"), agent: true, sorte: "familles" },
  { cle: "commandBlock", libelle: tr("Commandes interdites"), agent: true, sorte: "commandes" },
  { cle: "commandAsk", libelle: tr("Commandes toujours demandées"), agent: true, sorte: "commandes" },
  { cle: "network", libelle: tr("Réseau des conteneurs"), agent: true, sorte: "choix", choix: MODES_RESEAU },
  { cle: "networkLists", libelle: tr("Réseau : listes cochées"), agent: true, sorte: "listes" },
  { cle: "networkAllow", libelle: tr("Réseau : domaines autorisés"), agent: true, sorte: "domaines" },
  { cle: "networkBlock", libelle: tr("Réseau : domaines bloqués"), agent: true, sorte: "domaines" },
  { cle: "browser", libelle: tr("Navigateur des agents"), agent: true, sorte: "choix", choix: MODES_NAVIGATEUR },
  { cle: "graphicApps", libelle: tr("Applications à fenêtre"), agent: true, sorte: "choix", choix: APPLIS_GRAPHIQUES },
  { cle: "nestedPodman", libelle: tr("Podman dans les conteneurs"), agent: false, sorte: "case" },
  { cle: "projectContainer", libelle: tr("Un conteneur par projet"), agent: false, sorte: "case" },
  { cle: "strongBarrier", libelle: tr("Barrière renforcée"), agent: false, sorte: "case" },
  { cle: "kvm", libelle: tr("Machines virtuelles rapides"), agent: false, sorte: "case" },
  { cle: "contextMax", libelle: tr("Contexte max (jetons)"), agent: true, sorte: "facultatif", min: 1000 },
  { cle: "compactAt", libelle: tr("Compacter à (% du contexte max)"), agent: true, sorte: "facultatif", min: 0 },
  { cle: "observationDelay", libelle: tr("Délai des observations (ms)"), agent: true, sorte: "nombre", min: 100 },
  // Le débit d'une carte est celui de l'agent qui l'a créée (docs/cartes.md § 12).
  { cle: "busRate", libelle: tr("Bus des cartes : événements par seconde et par carte"), agent: true, sorte: "nombre", min: 1 },
  // La voix est celle du projet : le champ du fil s'adresse à plusieurs agents.
  { cle: "voiceEngine", libelle: tr("Voix : transcription"), agent: false, sorte: "choix", choix: MOTEURS_VOIX },
  { cle: "voiceModel", libelle: tr("Voix : modèle"), agent: false, sorte: "modele" },
  { cle: "voiceLanguage", libelle: tr("Voix : langue"), agent: false, sorte: "choix", choix: LANGUES },
  { cle: "voiceAutoSend", libelle: tr("Voix : envoyer le message aussitôt dicté"), agent: false, sorte: "case" },
  { cle: "voicePause", libelle: tr("Conversation : silence qui finit une demande (secondes)"), agent: false, sorte: "secondes", min: 0.3 },
  { cle: "voiceDelay", libelle: tr("Conversation : temps pour annuler l'envoi (secondes)"), agent: false, sorte: "secondes", min: 0 },
  { cle: "voiceCondenser", libelle: tr("Conversation : retirer les hésitations avec"), agent: false, sorte: "condenseur" },
  { cle: "voiceBusy", libelle: tr("Conversation : si l'agent travaille quand tu parles"), agent: false, sorte: "choix", choix: PENDANT_LE_TRAVAIL },
  { cle: "voiceSensitivity", libelle: tr("Conversation : sensibilité du micro"), agent: false, sorte: "choix", choix: SENSIBILITES },
  // Un agent a sa voix ou sa vitesse : on reconnaît qui parle (docs/lecture.md).
  { cle: "speech", libelle: tr("Lire les messages à voix haute"), agent: true, sorte: "choix", choix: LECTURES },
  { cle: "speechVoice", libelle: tr("Voix qui lit"), agent: true, sorte: "voix" },
  { cle: "speechSpeed", libelle: tr("Vitesse de lecture (%)"), agent: true, sorte: "nombre", min: 50, max: 200 },
  { cle: "speechLanguage", libelle: tr("Langue lue"), agent: false, sorte: "choix", choix: LANGUES },
  { cle: "voiceReply", libelle: tr("Conversation : lire les réponses à voix haute"), agent: false, sorte: "case" },
  // Les cartes sont celles du projet (docs/cartes.md).
  { cle: "cardNetwork", libelle: tr("Réseau des cartes"), agent: false, sorte: "choix", choix: MODES_RESEAU_CARTES },
  { cle: "cardHistory", libelle: tr("Historique du code des cartes"), agent: false, sorte: "case" },
  { cle: "codeHistory", libelle: tr("Versions des fichiers : place gardée (Mo)"), agent: false, sorte: "nombre", min: 0 },
  // C'est l'humain qui commite et qui ouvre un terminal (docs/code.md, docs/terminal.md).
  { cle: "gitIdentity", libelle: tr("Auteur des commits"), agent: false, sorte: "identite" },
  { cle: "codeDiagnostics", libelle: tr("Diagnostics du code"), agent: false, sorte: "case" },
  { cle: "terminalPc", libelle: tr("Terminal sur le PC, hors conteneur"), agent: false, sorte: "case" },
  // Les modules Rust se compilent pour tout le projet (docs/rust.md).
  { cle: "rustCrates", libelle: tr("Crates permises"), agent: false, sorte: "crates" },
  { cle: "rustCacheMb", libelle: tr("Compilations Rust : place gardée (Mio)"), agent: false, sorte: "nombre", min: 256, max: 51_200 },
  // C'est l'humain qui dépose (docs/cartes.md § 14).
  { cle: "dropFolder", libelle: tr("Dossier des fichiers déposés"), agent: false, sorte: "texte" },
  // L'index est celui du projet ; ce qu'un agent en fait se règle pour lui (docs/connaissances.md).
  { cle: "knowledge", libelle: tr("Recherche dans le projet"), agent: false, sorte: "choix", choix: RECHERCHES },
  { cle: "knowledgeModel", libelle: tr("Recherche par le sens"), agent: false, sorte: "choix", choix: RECHERCHES_PAR_LE_SENS },
  { cle: "knowledgeExclude", libelle: tr("Dossiers et motifs écartés de la recherche"), agent: false, sorte: "motifs" },
  { cle: "knowledgeCitations", libelle: tr("Citer les sources"), agent: true, sorte: "case" },
  { cle: "agentMemory", libelle: tr("Mémoire écrite par les agents"), agent: true, sorte: "case" },
  { cle: "methods", libelle: tr("Méthodes données aux agents"), agent: true, sorte: "case" },
  // Apprendre en travaillant (docs/apprentissage.md).
  { cle: "explainLevel", libelle: tr("Explications des agents"), agent: true, sorte: "choix", choix: EXPLICATIONS },
  { cle: "tryFirst", libelle: tr("Essaie d'abord"), agent: true, sorte: "case" },
  { cle: "confidenceBadge", libelle: tr("Badge de confiance"), agent: true, sorte: "case" },
  // Les sauvegardes sont celles du projet (docs/sauvegardes.md).
  { cle: "backupEvery", libelle: tr("Sauvegarde automatique toutes les (heures)"), agent: false, sorte: "nombre", min: 0 },
  { cle: "backupFiles", libelle: tr("Sauvegarder les fichiers du projet"), agent: false, sorte: "case" },
  // L'humain joint les images, à plusieurs agents (docs/captures.md).
  { cle: "imageMaxMb", libelle: tr("Taille d'une image (Mo)"), agent: false, sorte: "nombre", min: 1 },
  { cle: "imageMaxCount", libelle: tr("Images par message"), agent: false, sorte: "nombre", min: 1 },
  { cle: "clipSeconds", libelle: tr("Clip : durée (secondes)"), agent: false, sorte: "nombre", min: 1 },
  { cle: "clipFrames", libelle: tr("Clip : images gardées"), agent: false, sorte: "nombre", min: 2 },
  // Une version montrée est celle du projet (docs/apercu.md § 6).
  { cle: "previewFirst", libelle: tr("Montrer une version avant tous les tests"), agent: false, sorte: "case" },
  { cle: "previewTests", libelle: tr("Tests complets d'une version montrée"), agent: false, sorte: "choix", choix: DEPARTS_TESTS },
  { cle: "previewPending", libelle: tr("Versions montrées en attente de ton avis"), agent: false, sorte: "nombre", min: 1 },
  { cle: "testsGuard", libelle: tr("Te demander avant de retirer ou changer un test"), agent: false, sorte: "case" },
  { cle: "defectMinutes", libelle: tr("Minutes données à éprouver les tests d'une bonne version"), agent: false, sorte: "nombre", min: 0 },
  // Un flux est au projet, même quand un agent le lance (docs/flux.md).
  { cle: "flowLimit", libelle: tr("Flux en même temps"), agent: false, sorte: "nombre", min: 1 },
  { cle: "flowStepMinutes", libelle: tr("Durée d'une étape (minutes)"), agent: false, sorte: "nombre", min: 1 },
  { cle: "flowMinutes", libelle: tr("Durée d'un flux (minutes)"), agent: false, sorte: "nombre", min: 1 },
  { cle: "flowDepth", libelle: tr("Flux lancés l'un par l'autre"), agent: false, sorte: "nombre", min: 1 },
  { cle: "flowHistory", libelle: tr("Exécutions gardées par flux"), agent: false, sorte: "nombre", min: 1 },
  { cle: "flowVersions", libelle: tr("Versions gardées par flux"), agent: false, sorte: "nombre", min: 1 },
];

/** Réglages dont la valeur de l'application dépend du modèle de l'agent
 * (table « Modèles » des Réglages, voir docs/contexte.md). */
const PAR_MODELE: Cle[] = ["contextMax", "compactAt"];

/** Les réglages d'un niveau. */
export function reglagesDe(niveau: "projet" | "agent"): Reglage[] {
  return REGLAGES.filter((r) => niveau === "projet" || r.agent);
}

/** Les thèmes de la rubrique « Comportement » ; `prefixe` : ce que le titre
 * dit déjà, retiré du nom de chaque réglage. */
const THEMES: { titre: string; prefixe?: string; cles: Cle[] }[] = [
  {
    titre: tr("Travail des agents"),
    cles: ["agentGuidance", "workspace", "reserveMinutes", "relayLimit", "contextMax", "compactAt", "observationDelay"],
  },
  { titre: tr("Quand un agent tombe en panne"), cles: ["harnessRestarts", "modelFallback", "fallbackReturn"] },
  { titre: tr("Coûts"), cles: ["budget", "economyAt", "economyResume"] },
  { titre: tr("Conteneurs"), cles: ["containers", "cpus", "memory", "graphicApps", "nestedPodman", "projectContainer", "strongBarrier", "kvm"] },
  { titre: tr("Droits des agents"), cles: ["toolsOff", "commandBlock", "commandAsk"] },
  { titre: tr("Approbations"), prefixe: tr("Approbation : "), cles: [...APPROBATIONS.map((a): Cle => `approvals.${a.kind}`), "projectOptions", "projectMethods", "sharedMethods"] },
  { titre: tr("Réseau"), prefixe: tr("Réseau : "), cles: ["network", "networkLists", "networkAllow", "networkBlock", "browser"] },
  { titre: tr("Cartes et fichiers"), cles: ["cardNetwork", "cardHistory", "codeHistory", "busRate", "rustCrates", "rustCacheMb", "dropFolder"] },
  { titre: tr("Code et terminal"), cles: ["gitIdentity", "codeDiagnostics", "terminalPc"] },
  { titre: tr("Connaissances"), cles: ["knowledge", "knowledgeModel", "knowledgeExclude", "knowledgeCitations", "agentMemory", "methods"] },
  { titre: tr("Apprentissage"), cles: ["explainLevel", "tryFirst", "confidenceBadge"] },
  { titre: tr("Dicter"), prefixe: tr("Voix : "), cles: ["voiceEngine", "voiceModel", "voiceLanguage", "voiceAutoSend"] },
  {
    titre: tr("Converser"),
    prefixe: tr("Conversation : "),
    cles: ["voicePause", "voiceDelay", "voiceCondenser", "voiceBusy", "voiceSensitivity", "voiceReply"],
  },
  { titre: tr("Lire à voix haute"), cles: ["speech", "speechVoice", "speechSpeed", "speechLanguage"] },
  { titre: tr("Images et captures"), cles: ["imageMaxMb", "imageMaxCount", "clipSeconds", "clipFrames"] },
  { titre: tr("Versions montrées"), cles: ["previewFirst", "previewTests", "previewPending", "testsGuard", "defectMinutes"] },
  { titre: tr("Flux"), cles: ["flowLimit", "flowStepMinutes", "flowMinutes", "flowDepth", "flowHistory", "flowVersions"] },
  { titre: tr("Sauvegardes"), cles: ["backupEvery", "backupFiles"] },
];

/** La première lettre en capitale : un choix se lit seul dans sa liste. */
export const majuscule = (texte: string): string => texte.charAt(0).toUpperCase() + texte.slice(1);

/** Les réglages d'un niveau, rangés par thème ; un thème sans réglage à ce
 * niveau n'y est pas. */
export function parTheme(niveau: "projet" | "agent"): { titre: string; reglages: { reglage: Reglage; nom: string }[] }[] {
  const reglages = reglagesDe(niveau);
  // Stryker disable next-line StringLiteral: aucun libellé ne commence par la chaîne de Stryker, rien n'est retiré non plus
  return THEMES.map(({ titre, prefixe = "", cles }) => ({
    titre,
    reglages: cles
      .flatMap((cle) => reglages.filter((r) => r.cle === cle))
      .map((reglage) => ({
        reglage,
        nom: majuscule(reglage.libelle.startsWith(prefixe) ? reglage.libelle.slice(prefixe.length) : reglage.libelle),
      })),
  })).filter((t) => t.reglages.length > 0);
}

const categorie = (cle: Cle): ApprovalKind | null =>
  cle.startsWith("approvals.") ? (cle.slice("approvals.".length) as ApprovalKind) : null;

/** La valeur qu'un niveau remplace, ou `undefined` s'il hérite. */
export function lire(o: Overrides | undefined, cle: Cle): Valeur | undefined {
  const k = categorie(cle);
  const v = k ? o?.approvals?.[k] : o?.[cle as keyof Omit<Overrides, "approvals">];
  return v ?? undefined;
}

/** Le niveau avec ce réglage remplacé, ou hérité (`undefined`). */
export function ecrire<T extends Overrides>(o: T, cle: Cle, valeur: Valeur | undefined): T {
  const k = categorie(cle);
  if (!k) {
    const { [cle as keyof Overrides]: _, ...reste } = o;
    return (valeur === undefined ? reste : { ...reste, [cle]: valeur }) as T;
  }
  const { [k]: __, ...autres } = o.approvals ?? {};
  const approvals = valeur === undefined ? autres : { ...autres, [k]: valeur as ApprovalMode };
  const { approvals: ___, ...reste } = o;
  return (Object.keys(approvals).length === 0 ? reste : { ...reste, approvals }) as T;
}

/** La valeur de l'application ; une catégorie d'approbation absente demande. */
export function valeurApp(s: Settings, cle: Cle): Valeur {
  const k = categorie(cle);
  if (k) return s.approvals[k] ?? "ask";
  if (PAR_MODELE.includes(cle)) return "modele";
  if (cle === "gitIdentity") return s.gitIdentity ?? { name: "", email: "" };
  return s[cle as Exclude<Cle, `approvals.${string}` | "contextMax" | "compactAt" | "gitIdentity">];
}

/** En mots, une valeur que son champ ne montre pas seul : automatique, vide
 * ou héritée. */
export function afficher(cle: Cle, valeur: Valeur): string {
  if (cle === "voiceModel") return tr("automatique (le premier installé)");
  if (cle === "voiceCondenser") return tr("aucun (texte exact)");
  if (cle === "cpus") return tr("automatique (moitié des cœurs)");
  if (cle === "memory") return tr("automatique (4 Go)");
  if (cle === "contextMax") return valeur === "modele" ? tr("selon le modèle") : tr("{valeur} jetons", { valeur: valeur.toLocaleString(region()) });
  if (valeur === "modele") return tr("selon le modèle (80 %)");
  return valeur === 0 ? tr("jamais") : `${valeur} %`;
}

/** L'état d'un réglage vu du projet (`agent` nul) ou d'un agent : sa valeur,
 * d'où elle vient, et si ce niveau la remplace. */
export function etat(
  s: Settings,
  projet: Overrides,
  agent: Overrides | null,
  cle: Cle,
): { valeur: Valeur; source: Niveau; remplace: boolean; libelle: string } {
  // Chaque niveau a son budget, et tous s'appliquent.
  if (cle === "budget") {
    const propre = lire(agent ?? projet, cle);
    return {
      valeur: propre ?? { period: "month" },
      source: agent ? "agent" : "projet",
      remplace: propre !== undefined,
      libelle: propre ? tr("propre à ce niveau") : tr("sans budget"),
    };
  }
  // Chaque niveau ajoute la sienne à celle de l'application (docs/methodes.md § 5).
  if (cle === "agentGuidance") {
    const propre = lire(agent ?? projet, cle) || "";
    return {
      valeur: propre,
      source: agent ? "agent" : "projet",
      remplace: propre !== "",
      libelle: propre ? tr("ajoutée à ce niveau") : tr("rien d'ajouté"),
    };
  }
  const { valeur, source } = herite(valeurApp(s, cle), lire(projet, cle), agent ? lire(agent, cle) : undefined);
  const remplace = source === (agent ? "agent" : "projet");
  // La valeur est déjà dans le champ, à côté.
  const libelle = remplace ? tr("remplacé") : source === "projet" ? tr("hérité du projet") : tr("hérité de l'application");
  return { valeur, source, remplace, libelle };
}

/** D'où vient la valeur affichée, en un mot. */
export function origine(e: { source: Niveau; remplace: boolean }): string {
  if (e.remplace) return tr("Remplacé");
  return e.source === "projet" ? tr("Hérité du projet") : tr("Hérité");
}

const CHAMPS = [
  "containers",
  "relayLimit",
  "cpus",
  "memory",
  "network",
  "networkLists",
  "networkAllow",
  "networkBlock",
  "browser",
  "graphicApps",
  "nestedPodman",
  "projectContainer",
  "strongBarrier",
  "kvm",
  "gitIdentity",
  "terminalPc",
  "codeDiagnostics",
  "toolsOff",
  "commandBlock",
  "commandAsk",
  "contextMax",
  "compactAt",
  "observationDelay",
  "busRate",
  "agentGuidance",
  "workspace",
  "harnessRestarts",
  "budget",
  "economyAt",
  "economyResume",
  "modelFallback",
  "fallbackReturn",
  "voiceEngine",
  "voiceModel",
  "voiceLanguage",
  "voiceAutoSend",
  "voicePause",
  "voiceDelay",
  "voiceCondenser",
  "voiceBusy",
  "voiceSensitivity",
  "speech",
  "speechVoice",
  "speechSpeed",
  "speechLanguage",
  "voiceReply",
  "cardNetwork",
  "cardHistory",
  "codeHistory",
  "reserveMinutes",
  "dropFolder",
  "knowledge",
  "knowledgeModel",
  "knowledgeExclude",
  "knowledgeCitations",
  "agentMemory",
  "explainLevel",
  "tryFirst",
  "confidenceBadge",
  "projectOptions",
  "methods",
  "projectMethods",
  "sharedMethods",
  "backupEvery",
  "backupFiles",
  "imageMaxMb",
  "imageMaxCount",
  "clipSeconds",
  "clipFrames",
  "previewFirst",
  "previewTests",
  "previewPending",
  "testsGuard",
  "defectMinutes",
  "flowLimit",
  "flowStepMinutes",
  "flowMinutes",
  "flowDepth",
  "flowHistory",
  "flowVersions",
  "rustCrates",
  "rustCacheMb",
] as const;

/** Les seuls réglages remplacés d'un projet (ou d'un agent), sans valeur nulle. */
export function overridesOf(o: Overrides): Overrides {
  const out: Record<string, unknown> = {};
  for (const champ of CHAMPS) if (o[champ] != null) out[champ] = o[champ];
  if (o.approvals && Object.keys(o.approvals).length > 0) out.approvals = o.approvals;
  return out as Overrides;
}

/** Tout ce que règle un projet, avec ces agents : le moteur remplace l'ensemble. */
export const corpsDuProjet = (p: ProjectInfo, agents: ProjectAgent[]): ProjectSettingsBody => ({
  ...overridesOf(p),
  agents,
  accent: p.accent ?? null,
  extraFolders: p.extraFolders ?? [],
  mcpServers: p.mcpServers ?? [],
  workdir: p.workdir ?? null,
  archived: p.archived ?? false,
});
