import { describe, expect, it } from "vitest";

import type { Overrides, ProjectAgent, ProjectInfo, Settings } from "./api";
import {
  type Cle,
  LANGUES,
  REGLAGES,
  afficher,
  ecrire,
  etat,
  herite,
  lire,
  majuscule,
  origine,
  overridesOf,
  parTheme,
  reglagesDe,
  valeurApp, corpsDuProjet } from "./heritage";

const app = (patch: Partial<Settings> = {}): Settings => ({
  theme: "system",
  accent: null,
  harnesses: {},
  defaultHarness: null,
  writeMode: "direct",
  relayLimit: 8,
  updateCheck: "daily",
  harnessVersions: {},
  journalSize: 5,
  shortcuts: {},
  containers: "auto",
  extraFolders: [],
  approvals: {},
  cpus: "auto",
  memory: "auto",
  machineCores: "auto",
  machineMemory: "auto",
  emergencyShortcut: "Ctrl+Shift+Backspace",
  network: "allowlist",
  networkLists: ["fournisseur"],
  networkAllow: [],
  networkBlock: [],
  browser: "rules",
  graphicApps: "card",
  nestedPodman: false,
  projectContainer: false,
  strongBarrier: false,
  kvm: false,
  terminalPc: false,
  codeDiagnostics: false,
  secrets: [],
  observationDelay: 1000,
  busRate: 50,
  rustCrates: [],
  rustCacheMb: 2048,
  agentGuidance: "",
  workspace: "shared",
  modelFallback: [],
  roles: [],
  fallbackReturn: 60,
  harnessRestarts: 1,
  budget: { period: "month" },
  costAlert: 100,
  economyAt: 0,
  economyResume: false,
  voiceEngine: "binome",
  voiceModel: "auto",
  voiceLanguage: "auto",
  voiceAutoSend: false,
  voicePause: 1000,
    voiceDelay: 800,
    voiceCondenser: "",
    voiceBusy: "wait",
    voiceSensitivity: "normal",
    speech: "button",
    speechVoice: "auto",
    speechSpeed: 100,
    speechLanguage: "auto",
    voiceReply: false,
    voiceWords: { stop: ["stop"], wait: [], cancel: [] },
    voiceShortcut: "Ctrl+Space",
  modelsDir: null,
  cardNetwork: "ask",
  cardHistory: true,
  codeHistory: 300,
  knowledge: "on",
  knowledgeModel: "auto",
  knowledgeExclude: [],
  toolsOff: [],
  commandBlock: [],
  commandAsk: ["sudo"],
  knowledgeCitations: true,
  agentMemory: true,
  explainLevel: "off",
  tryFirst: false,
  confidenceBadge: false,
  projectOptions: "demander",
  methods: true,
  projectMethods: "autoriser",
  sharedMethods: "demander",
  reserveMinutes: 60,
  dropFolder: "deposes",
  backupEvery: 24,
  backupFiles: true,
  backupDir: null,
  backupDays: 7,
  backupWeeks: 4,
  backupExclude: [],
  imageMaxMb: 5,
  imageMaxCount: 8,
  clipSeconds: 5,
  clipFrames: 4,
  previewFirst: true,
  previewTests: "now",
  previewPending: 1,
  testsGuard: true,
  defectMinutes: 5,
  flowLimit: 3,
  flowStepMinutes: 10,
  flowMinutes: 60,
  flowDepth: 3,
  flowHistory: 50,
  flowVersions: 30,
  captureShortcut: "Ctrl+Alt+C",
  ...patch,
});

const agent = (patch: Partial<ProjectAgent> = {}): ProjectAgent => ({
  id: "a1",
  name: "Assistant",
  harness: "opencode",
  model: null,
  effort: null,
  ...patch,
});

describe("langues de la dictée", () => {
  it("commencent par la détection, puis les codes ISO 639-1 nommés en français", () => {
    expect(LANGUES).toEqual([
      { valeur: "auto", libelle: "détectée" },
      { valeur: "fr", libelle: "français" },
      { valeur: "en", libelle: "anglais" },
      { valeur: "de", libelle: "allemand" },
      { valeur: "es", libelle: "espagnol" },
      { valeur: "it", libelle: "italien" },
      { valeur: "pt", libelle: "portugais" },
      { valeur: "nl", libelle: "néerlandais" },
      { valeur: "pl", libelle: "polonais" },
      { valeur: "uk", libelle: "ukrainien" },
      { valeur: "ru", libelle: "russe" },
      { valeur: "ar", libelle: "arabe" },
      { valeur: "zh", libelle: "chinois" },
      { valeur: "ja", libelle: "japonais" },
    ]);
  });
});

describe("héritage à trois niveaux", () => {
  it("prend la valeur du niveau le plus bas qui la remplace", () => {
    expect(herite(1)).toEqual({ valeur: 1, source: "application" });
    expect(herite(1, 2)).toEqual({ valeur: 2, source: "projet" });
    expect(herite(1, 2, 3)).toEqual({ valeur: 3, source: "agent" });
    expect(herite(1, undefined, 3)).toEqual({ valeur: 3, source: "agent" });
    expect(herite(1, null, null)).toEqual({ valeur: 1, source: "application" });
    // Zéro est une vraie valeur, pas un héritage.
    expect(herite(1, 0)).toEqual({ valeur: 0, source: "projet" });
  });

  it("lit et écrit chaque réglage, catégorie d'approbation comprise", () => {
    let o: Overrides = ecrire({}, "containers", "off");
    expect(o).toEqual({ containers: "off" });
    o = ecrire(o, "approvals.delete", "first");
    o = ecrire(o, "approvals.push", "auto");
    expect(lire(o, "approvals.delete")).toBe("first");
    expect(lire(o, "containers")).toBe("off");
    expect(lire(o, "cpus")).toBeUndefined();
    expect(lire(undefined, "cpus")).toBeUndefined();
    expect(lire(undefined, "approvals.delete")).toBeUndefined();
    // Une clé longue n'est pas prise pour une catégorie.
    expect(lire(ecrire({}, "flowStepMinutes", 3), "flowStepMinutes")).toBe(3);
    expect(ecrire({}, "flowStepMinutes", 3)).toEqual({ flowStepMinutes: 3 });
    // Hériter retire la valeur ; sans catégorie, plus d'objet `approvals`.
    o = ecrire(o, "approvals.delete", undefined);
    expect(o.approvals).toEqual({ push: "auto" });
    o = ecrire(o, "approvals.push", undefined);
    expect("approvals" in o).toBe(false);
    o = ecrire(o, "containers", undefined);
    expect(o).toEqual({});
    // Les autres champs de l'agent restent.
    expect(ecrire(agent({ folders: ["Docs"] }), "cpus", 2)).toEqual(agent({ folders: ["Docs"], cpus: 2 }));
  });

  it("donne la valeur de l'application, approbations à « demander » par défaut", () => {
    const s = app({ approvals: { delete: "auto" }, cpus: 4, relayLimit: 3 });
    expect(valeurApp(s, "approvals.delete")).toBe("auto");
    expect(valeurApp(s, "approvals.flow")).toBe("ask");
    expect(valeurApp(s, "cpus")).toBe(4);
    expect(valeurApp(s, "relayLimit")).toBe(3);
  });

  it("montre la source de chaque réglage au projet et à l'agent", () => {
    const s = app({ memory: 2048 });
    expect(etat(s, {}, null, "memory")).toEqual({
      valeur: 2048,
      source: "application",
      remplace: false,
      libelle: "hérité de l'application",
    });
    expect(etat(s, { memory: "none" }, null, "memory")).toEqual({
      valeur: "none",
      source: "projet",
      remplace: true,
      libelle: "remplacé",
    });
    // Vu de l'agent, le projet est le niveau au-dessus.
    expect(etat(s, { memory: "none" }, agent(), "memory")).toEqual({
      valeur: "none",
      source: "projet",
      remplace: false,
      libelle: "hérité du projet",
    });
    expect(etat(s, { memory: "none" }, agent({ memory: 512 }), "memory").libelle).toBe("remplacé");
    expect(etat(s, {}, agent(), "approvals.delete").libelle).toBe("hérité de l'application");
  });

  it("dit en mots ce que le champ ne montre pas seul", () => {
    expect(afficher("cpus", "auto")).toBe("automatique (moitié des cœurs)");
    expect(afficher("memory", "auto")).toBe("automatique (4 Go)");
    expect(afficher("voiceModel", "auto")).toBe("automatique (le premier installé)");
    expect(afficher("voiceCondenser", "")).toBe("aucun (texte exact)");
    expect(afficher("contextMax", "modele")).toBe("selon le modèle");
    expect(afficher("contextMax", 120000)).toMatch(/^120\s000 jetons$/);
    expect(afficher("compactAt", "modele")).toBe("selon le modèle (80 %)");
    expect(afficher("compactAt", 0)).toBe("jamais");
    expect(afficher("compactAt", 70)).toBe("70 %");
  });

  it("hérite la voix de l'application, et un « non » du projet la remplace", () => {
    const s = app({ voiceAutoSend: true, voiceLanguage: "fr" });
    expect(valeurApp(s, "voiceAutoSend")).toBe(true);
    expect(valeurApp(s, "voiceModel")).toBe("auto");
    expect(etat(s, {}, null, "voiceLanguage")).toEqual({ valeur: "fr", source: "application", remplace: false, libelle: "hérité de l'application" });
    const projet = ecrire({}, "voiceAutoSend", false);
    expect(projet).toEqual({ voiceAutoSend: false });
    expect(lire(projet, "voiceAutoSend")).toBe(false);
    expect(etat(s, projet, null, "voiceAutoSend")).toEqual({ valeur: false, source: "projet", remplace: true, libelle: "remplacé" });
    expect(etat(s, projet, agent(), "voiceAutoSend").libelle).toBe("hérité du projet");
    expect(LANGUES.slice(0, 3)).toEqual([
      { valeur: "auto", libelle: "détectée" },
      { valeur: "fr", libelle: "français" },
      { valeur: "en", libelle: "anglais" },
    ]);
  });

  it("décrit chaque réglage pour l'interface", () => {
    const approbation = (cle: string, libelle: string) => ({ cle, libelle, agent: true, sorte: "choix", choix: [
      { valeur: "ask", libelle: "demander à chaque fois" },
      { valeur: "first", libelle: "demander la première fois" },
      { valeur: "auto", libelle: "automatique" },
    ] });
    expect(REGLAGES).toEqual([
      { cle: "agentGuidance", libelle: "Consigne des agents", agent: true, sorte: "consigne" },
      { cle: "workspace", libelle: "Dossier de travail des agents", agent: true, sorte: "choix", choix: [
        { valeur: "shared", libelle: "Un dossier par fil, réuni à chaque étape" },
        { valeur: "project", libelle: "Tous dans le dossier du projet" },
        { valeur: "copy", libelle: "Une copie à relire" },
      ] },
      { cle: "reserveMinutes", libelle: "Fichier réservé : se libère après (minutes sans nouvelles de l'agent, 0 : jamais)", agent: false, sorte: "nombre", min: 0 },
      { cle: "harnessRestarts", libelle: "Relances d'un harness qui plante", agent: true, sorte: "nombre", min: 0 },
      { cle: "modelFallback", libelle: "Modèles de secours", agent: true, sorte: "secours" },
      { cle: "fallbackReturn", libelle: "Retour au premier modèle (minutes, 0 : à la demande)", agent: true, sorte: "nombre", min: 0 },
      { cle: "budget", libelle: "Budget", agent: true, sorte: "budget" },
      { cle: "economyAt", libelle: "Mode économie à partir de (% de l'abonnement, 0 : jamais)", agent: true, sorte: "nombre", min: 0 },
      { cle: "economyResume", libelle: "Reprendre seul au renouvellement de l'abonnement", agent: true, sorte: "case" },
      { cle: "containers", libelle: "Conteneurs", agent: true, sorte: "choix", choix: [
        { valeur: "auto", libelle: "Automatique (Podman, sinon Docker)" },
        { valeur: "podman", libelle: "Podman" },
        { valeur: "docker", libelle: "Docker" },
        { valeur: "off", libelle: "Sur le PC, sans conteneur" },
      ] },
      { cle: "relayLimit", libelle: "Échanges entre agents avant pause", agent: false, sorte: "nombre", min: 1 },
      { cle: "cpus", libelle: "Processeurs par conteneur", agent: true, sorte: "limite", min: 1 },
      { cle: "memory", libelle: "Mémoire par conteneur (Mo)", agent: true, sorte: "limite", min: 64 },
      approbation("approvals.permission", "Approbation : demandes du harness"),
      approbation("approvals.delete", "Approbation : suppressions"),
      approbation("approvals.commit", "Approbation : commits Git"),
      approbation("approvals.push", "Approbation : push Git"),
      approbation("approvals.pull", "Approbation : récupérations Git"),
      approbation("approvals.network", "Approbation : accès réseau nouveau"),
      approbation("approvals.flow", "Approbation : flux créés par un agent"),
      approbation("approvals.card", "Approbation : écritures des cartes"),
      approbation("approvals.merge", "Approbation : travail rendu depuis une copie"),
      approbation("approvals.backend", "Approbation : droits du back-end d'une carte"),
      approbation("approvals.image", "Approbation : image demandée à un service"),
      { cle: "projectOptions", libelle: "Approbation : options ajoutées au projet", agent: true, sorte: "choix", choix: [
        { valeur: "demander", libelle: "demander à chaque fois" },
        { valeur: "autoriser", libelle: "automatique" },
        { valeur: "refuser", libelle: "refuser" },
      ] },
      { cle: "projectMethods", libelle: "Approbation : méthodes du projet", agent: true, sorte: "choix", choix: [
        { valeur: "demander", libelle: "demander à chaque fois" },
        { valeur: "autoriser", libelle: "automatique" },
        { valeur: "refuser", libelle: "refuser" },
      ] },
      { cle: "sharedMethods", libelle: "Approbation : méthodes de tous les projets", agent: true, sorte: "choix", choix: [
        { valeur: "demander", libelle: "demander à chaque fois" },
        { valeur: "autoriser", libelle: "automatique" },
        { valeur: "refuser", libelle: "refuser" },
      ] },
      { cle: "toolsOff", libelle: "Outils de Binome", agent: true, sorte: "familles" },
      { cle: "commandBlock", libelle: "Commandes interdites", agent: true, sorte: "commandes" },
      { cle: "commandAsk", libelle: "Commandes toujours demandées", agent: true, sorte: "commandes" },
      { cle: "network", libelle: "Réseau des conteneurs", agent: true, sorte: "choix", choix: [
        { valeur: "allowlist", libelle: "liste blanche : domaines cochés" },
        { valeur: "blocklist", libelle: "liste noire : sauf les bloqués" },
        { valeur: "unlimited", libelle: "illimité : réseau du PC" },
      ] },
      { cle: "networkLists", libelle: "Réseau : listes cochées", agent: true, sorte: "listes" },
      { cle: "networkAllow", libelle: "Réseau : domaines autorisés", agent: true, sorte: "domaines" },
      { cle: "networkBlock", libelle: "Réseau : domaines bloqués", agent: true, sorte: "domaines" },
      { cle: "browser", libelle: "Navigateur des agents", agent: true, sorte: "choix", choix: [
        { valeur: "rules", libelle: "règles du réseau, ou sur demande" },
        { valeur: "open", libelle: "Internet, sauf PC et réseau local" },
        { valeur: "off", libelle: "pas de navigateur" },
      ] },
      { cle: "graphicApps", libelle: "Applications à fenêtre", agent: true, sorte: "choix", choix: [
        { valeur: "card", libelle: "dans la carte Aperçu" },
        { valeur: "desktop", libelle: "sur ton bureau (Wayland, son, processeur graphique)" },
        { valeur: "desktopX11", libelle: "sur ton bureau, X11 compris (elle peut observer tes autres fenêtres)" },
      ] },
      { cle: "nestedPodman", libelle: "Podman dans les conteneurs", agent: false, sorte: "case" },
      { cle: "projectContainer", libelle: "Un conteneur par projet", agent: false, sorte: "case" },
      { cle: "strongBarrier", libelle: "Barrière renforcée", agent: false, sorte: "case" },
      { cle: "kvm", libelle: "Machines virtuelles rapides", agent: false, sorte: "case" },
      { cle: "contextMax", libelle: "Contexte max (jetons)", agent: true, sorte: "facultatif", min: 1000 },
      { cle: "compactAt", libelle: "Compacter à (% du contexte max)", agent: true, sorte: "facultatif", min: 0 },
      { cle: "observationDelay", libelle: "Délai des observations (ms)", agent: true, sorte: "nombre", min: 100 },
      { cle: "busRate", libelle: "Bus des cartes : événements par seconde et par carte", agent: true, sorte: "nombre", min: 1 },
      { cle: "voiceEngine", libelle: "Voix : transcription", agent: false, sorte: "choix", choix: [
        { valeur: "binome", libelle: "par Binome, sur ce PC" },
        { valeur: "tool", libelle: "par l'outil de dictée du PC" },
        { valeur: "off", libelle: "pas de micro" },
      ] },
      { cle: "voiceModel", libelle: "Voix : modèle", agent: false, sorte: "modele" },
      { cle: "voiceLanguage", libelle: "Voix : langue", agent: false, sorte: "choix", choix: LANGUES },
      { cle: "voiceAutoSend", libelle: "Voix : envoyer le message aussitôt dicté", agent: false, sorte: "case" },
      { cle: "voicePause", libelle: "Conversation : silence qui finit une demande (secondes)", agent: false, sorte: "secondes", min: 0.3 },
      { cle: "voiceDelay", libelle: "Conversation : temps pour annuler l'envoi (secondes)", agent: false, sorte: "secondes", min: 0 },
      { cle: "voiceCondenser", libelle: "Conversation : retirer les hésitations avec", agent: false, sorte: "condenseur" },
      { cle: "voiceBusy", libelle: "Conversation : si l'agent travaille quand tu parles", agent: false, sorte: "choix", choix: [
              { valeur: "wait", libelle: "attendre la fin de son tour" },
              { valeur: "interrupt", libelle: "l'interrompre" },
            ] },
      { cle: "voiceSensitivity", libelle: "Conversation : sensibilité du micro", agent: false, sorte: "choix", choix: [
              { valeur: "low", libelle: "faible (lieu bruyant)" },
              { valeur: "normal", libelle: "normale" },
              { valeur: "high", libelle: "forte (voix basse)" },
            ] },
      { cle: "speech", libelle: "Lire les messages à voix haute", agent: true, sorte: "choix", choix: [
        { valeur: "button", libelle: "au bouton « Lire »" },
        { valeur: "auto", libelle: "dès que l'agent me répond" },
        { valeur: "off", libelle: "jamais, sans bouton" },
      ] },
      { cle: "speechVoice", libelle: "Voix qui lit", agent: true, sorte: "voix" },
      { cle: "speechSpeed", libelle: "Vitesse de lecture (%)", agent: true, sorte: "nombre", min: 50, max: 200 },
      { cle: "speechLanguage", libelle: "Langue lue", agent: false, sorte: "choix", choix: LANGUES },
      { cle: "voiceReply", libelle: "Conversation : lire les réponses à voix haute", agent: false, sorte: "case" },
      { cle: "cardNetwork", libelle: "Réseau des cartes", agent: false, sorte: "choix", choix: [
        { valeur: "ask", libelle: "carte par carte" },
        { valeur: "all", libelle: "toutes les cartes" },
        { valeur: "none", libelle: "aucune" },
      ] },
      { cle: "cardHistory", libelle: "Historique du code des cartes", agent: false, sorte: "case" },
      { cle: "codeHistory", libelle: "Versions des fichiers : place gardée (Mo)", agent: false, sorte: "nombre", min: 0 },
      { cle: "gitIdentity", libelle: "Auteur des commits", agent: false, sorte: "identite" },
      { cle: "codeDiagnostics", libelle: "Diagnostics du code", agent: false, sorte: "case" },
      { cle: "terminalPc", libelle: "Terminal sur le PC, hors conteneur", agent: false, sorte: "case" },
      { cle: "rustCrates", libelle: "Crates permises", agent: false, sorte: "crates" },
      { cle: "rustCacheMb", libelle: "Compilations Rust : place gardée (Mio)", agent: false, sorte: "nombre", min: 256, max: 51_200 },
      { cle: "dropFolder", libelle: "Dossier des fichiers déposés", agent: false, sorte: "texte" },
      { cle: "knowledge", libelle: "Recherche dans le projet", agent: false, sorte: "choix", choix: [
        { valeur: "on", libelle: "allumée" },
        { valeur: "off", libelle: "éteinte, index effacé" },
      ] },
      { cle: "knowledgeModel", libelle: "Recherche par le sens", agent: false, sorte: "choix", choix: [
        { valeur: "auto", libelle: "avec le modèle installé" },
        { valeur: "off", libelle: "éteinte, par mots seulement" },
      ] },
      { cle: "knowledgeExclude", libelle: "Dossiers et motifs écartés de la recherche", agent: false, sorte: "motifs" },
      { cle: "knowledgeCitations", libelle: "Citer les sources", agent: true, sorte: "case" },
      { cle: "agentMemory", libelle: "Mémoire écrite par les agents", agent: true, sorte: "case" },
      { cle: "methods", libelle: "Méthodes données aux agents", agent: true, sorte: "case" },
      { cle: "explainLevel", libelle: "Explications des agents", agent: true, sorte: "choix", choix: [
        { valeur: "off", libelle: "éteintes" },
        { valeur: "short", libelle: "une phrase par choix" },
        { valeur: "detailed", libelle: "détaillées : raison, autre option, prix" },
        { valeur: "beginner", libelle: "pas à pas, pour débuter" },
      ] },
      { cle: "tryFirst", libelle: "Essaie d'abord", agent: true, sorte: "case" },
      { cle: "confidenceBadge", libelle: "Badge de confiance", agent: true, sorte: "case" },
      { cle: "backupEvery", libelle: "Sauvegarde automatique toutes les (heures)", agent: false, sorte: "nombre", min: 0 },
      { cle: "backupFiles", libelle: "Sauvegarder les fichiers du projet", agent: false, sorte: "case" },
      { cle: "imageMaxMb", libelle: "Taille d'une image (Mo)", agent: false, sorte: "nombre", min: 1 },
      { cle: "imageMaxCount", libelle: "Images par message", agent: false, sorte: "nombre", min: 1 },
      { cle: "clipSeconds", libelle: "Clip : durée (secondes)", agent: false, sorte: "nombre", min: 1 },
      { cle: "clipFrames", libelle: "Clip : images gardées", agent: false, sorte: "nombre", min: 2 },
      { cle: "previewFirst", libelle: "Montrer une version avant tous les tests", agent: false, sorte: "case" },
      {
        cle: "previewTests",
        libelle: "Tests complets d'une version montrée",
        agent: false,
        sorte: "choix",
        choix: [
          { valeur: "now", libelle: "dès qu'elle est montrée" },
          { valeur: "after", libelle: "quand je l'ai trouvée bonne" },
          { valeur: "off", libelle: "jamais" },
        ],
      },
      { cle: "previewPending", libelle: "Versions montrées en attente de ton avis", agent: false, sorte: "nombre", min: 1 },
      { cle: "testsGuard", libelle: "Te demander avant de retirer ou changer un test", agent: false, sorte: "case" },
      { cle: "defectMinutes", libelle: "Minutes données à éprouver les tests d'une bonne version", agent: false, sorte: "nombre", min: 0 },
      { cle: "flowLimit", libelle: "Flux en même temps", agent: false, sorte: "nombre", min: 1 },
      { cle: "flowStepMinutes", libelle: "Durée d'une étape (minutes)", agent: false, sorte: "nombre", min: 1 },
      { cle: "flowMinutes", libelle: "Durée d'un flux (minutes)", agent: false, sorte: "nombre", min: 1 },
      { cle: "flowDepth", libelle: "Flux lancés l'un par l'autre", agent: false, sorte: "nombre", min: 1 },
      { cle: "flowHistory", libelle: "Exécutions gardées par flux", agent: false, sorte: "nombre", min: 1 },
      { cle: "flowVersions", libelle: "Versions gardées par flux", agent: false, sorte: "nombre", min: 1 },
    ]);
  });

  it("propose à l'agent tout sauf le garde-fou du projet", () => {
    const projet = reglagesDe("projet").map((r) => r.cle);
    const agentSeul = reglagesDe("agent").map((r) => r.cle);
    expect(projet).toEqual(REGLAGES.map((r) => r.cle));
    expect(projet).toContain("relayLimit");
    expect(agentSeul).not.toContain("relayLimit");
    // La voix est celle du projet (le champ du fil s'adresse à plusieurs agents).
    expect(agentSeul.filter((c) => c.startsWith("voice"))).toEqual([]);
    expect(agentSeul.length).toBe(projet.length - 46);
    // C'est l'humain qui dépose.
    expect(agentSeul).not.toContain("dropFolder");
    // Les cartes sont celles du projet.
    expect(agentSeul.filter((c) => c.startsWith("card"))).toEqual([]);
    expect(agentSeul).not.toContain("codeHistory");
    // Les modules Rust se compilent pour tout le projet.
    expect(agentSeul.filter((c) => c.startsWith("rust"))).toEqual([]);
    // « Suggestion à accepter » n'a jamais rien changé aux outils des agents.
    expect(projet).toEqual([
      "agentGuidance",
      "workspace",
      "reserveMinutes",
      "harnessRestarts",
      "modelFallback",
      "fallbackReturn",
      "budget",
      "economyAt",
      "economyResume",
      "containers",
      "relayLimit",
      "cpus",
      "memory",
      "approvals.permission",
      "approvals.delete",
      "approvals.commit",
      "approvals.push",
      "approvals.pull",
      "approvals.network",
      "approvals.flow",
      "approvals.card",
      "approvals.merge", "approvals.backend",
      "approvals.image",
      "projectOptions",
      "projectMethods",
      "sharedMethods",
      "toolsOff",
      "commandBlock",
      "commandAsk",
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
      "contextMax",
      "compactAt",
      "observationDelay",
      "busRate",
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
      "gitIdentity",
      "codeDiagnostics",
      "terminalPc",
      "rustCrates",
      "rustCacheMb",
      "dropFolder",
      "knowledge",
      "knowledgeModel",
      "knowledgeExclude",
      "knowledgeCitations",
      "agentMemory",
      "methods",
      "explainLevel",
      "tryFirst",
      "confidenceBadge",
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
    ]);
  });

  it("n'hérite pas du budget : chaque niveau a le sien", () => {
    const s = app({ budget: { cents: 1000, period: "day" }, economyAt: 80 });
    const projet = { budget: { tokens: 5000, period: "week" as const } };
    expect(etat(s, {}, null, "budget")).toEqual({ valeur: { period: "month" }, source: "projet", remplace: false, libelle: "sans budget" });
    expect(etat(s, projet, null, "budget")).toEqual({ valeur: projet.budget, source: "projet", remplace: true, libelle: "propre à ce niveau" });
    expect(etat(s, projet, agent(), "budget")).toEqual({ valeur: { period: "month" }, source: "agent", remplace: false, libelle: "sans budget" });
    expect(etat(s, projet, agent(), "economyAt")).toMatchObject({ valeur: 80, source: "application" });
  });

  it("hérite des réglages des cartes", () => {
    const s = app();
    expect(valeurApp(s, "cardNetwork")).toBe("ask");
    expect(valeurApp(s, "cardHistory")).toBe(true);
    expect(etat(s, { cardHistory: false }, null, "cardHistory")).toMatchObject({ valeur: false, remplace: true });
    expect(etat(s, {}, null, "cardNetwork").libelle).toBe("hérité de l'application");
    expect(valeurApp(s, "dropFolder")).toBe("deposes");
    expect(etat(s, {}, null, "dropFolder").libelle).toBe("hérité de l'application");
    expect(etat(s, { dropFolder: "medias" }, null, "dropFolder")).toMatchObject({ valeur: "medias", remplace: true });
  });

  it("hérite de l'auteur des commits et du terminal", () => {
    const ada = { name: "Ada", email: "ada@b" };
    expect(valeurApp(app(), "gitIdentity")).toEqual({ name: "", email: "" });
    expect(etat(app({ gitIdentity: ada }), {}, null, "gitIdentity")).toMatchObject({ valeur: ada, remplace: false });
    expect(etat(app(), { gitIdentity: ada }, null, "gitIdentity")).toMatchObject({ valeur: ada, remplace: true });
    const o = { gitIdentity: ada, terminalPc: true, codeDiagnostics: false };
    expect(overridesOf(o)).toEqual(o);
    expect(etat(app(), {}, null, "terminalPc")).toMatchObject({ valeur: false, source: "application" });
  });

  it("hérite des réglages des connaissances", () => {
    const s = app();
    expect(etat(s, { knowledge: "off" }, null, "knowledge")).toMatchObject({ valeur: "off", remplace: true });
    expect(etat(s, { knowledgeCitations: false }, agent(), "knowledgeCitations")).toMatchObject({ valeur: false, source: "projet" });
    const o = { knowledge: "off", knowledgeModel: "off", knowledgeExclude: [], knowledgeCitations: false, agentMemory: false, projectOptions: "refuser" } as const;
    expect(overridesOf({ ...o, knowledgeExclude: [] })).toEqual(o);
  });

  it("hérite des réglages des méthodes, jusqu'à l'agent", () => {
    const s = app();
    expect(etat(s, {}, null, "methods")).toMatchObject({ valeur: true, source: "application" });
    expect(etat(s, { methods: false }, agent(), "methods")).toMatchObject({ valeur: false, source: "projet" });
    expect(etat(s, { projectMethods: "demander" }, agent({ projectMethods: "refuser" }), "projectMethods")).toMatchObject({ valeur: "refuser", source: "agent" });
    expect(etat(s, {}, agent(), "sharedMethods")).toMatchObject({ valeur: "demander", source: "application" });
    const o = { methods: false, projectMethods: "refuser", sharedMethods: "autoriser" } as const;
    expect(overridesOf(o)).toEqual(o);
  });

  it("chaque niveau a sa consigne, qui s'ajoute : rien n'est hérité dans le champ", () => {
    const s = app({ agentGuidance: "Celle de l'application." });
    expect(etat(s, {}, null, "agentGuidance")).toEqual({ valeur: "", source: "projet", remplace: false, libelle: "rien d'ajouté" });
    expect(etat(s, { agentGuidance: "Du projet." }, null, "agentGuidance")).toEqual({ valeur: "Du projet.", source: "projet", remplace: true, libelle: "ajoutée à ce niveau" });
    expect(etat(s, { agentGuidance: "Du projet." }, agent(), "agentGuidance")).toEqual({ valeur: "", source: "agent", remplace: false, libelle: "rien d'ajouté" });
    // Vide, elle n'ajoute rien, même gardée par une version d'avant.
    expect(etat(s, { agentGuidance: "" }, null, "agentGuidance").remplace).toBe(false);
    expect(overridesOf({ agentGuidance: "Du projet." })).toEqual({ agentGuidance: "Du projet." });
  });

  it("hérite des réglages d'apprentissage, jusqu'à l'agent", () => {
    const s = app();
    expect(etat(s, { explainLevel: "short" }, agent(), "explainLevel")).toMatchObject({ valeur: "short", source: "projet" });
    expect(etat(s, {}, null, "tryFirst")).toMatchObject({ valeur: false, source: "application" });
    const o = { explainLevel: "beginner", tryFirst: false, confidenceBadge: true } as const;
    expect(overridesOf(o)).toEqual(o);
  });

  it("aucun réglage présenté ne se perd à l'enregistrement du projet", () => {
    const remplaces = Object.fromEntries(REGLAGES.filter((r) => !r.cle.startsWith("approvals.")).map((r) => [r.cle, 0]));
    expect(overridesOf(remplaces as Overrides)).toEqual(remplaces);
  });

  it("hérite des réglages des sauvegardes", () => {
    const s = app();
    expect(etat(s, {}, null, "backupEvery").libelle).toBe("hérité de l'application");
    expect(etat(s, { backupEvery: 0 }, null, "backupEvery")).toMatchObject({ valeur: 0, remplace: true });
    expect(etat(s, { backupFiles: false }, null, "backupFiles")).toMatchObject({ valeur: false, remplace: true });
    expect(overridesOf({ backupEvery: 0, backupFiles: false })).toEqual({ backupEvery: 0, backupFiles: false });
  });

  it("hérite du contexte, dont la valeur de l'application dépend du modèle", () => {
    const s = app();
    expect(valeurApp(s, "contextMax")).toBe("modele");
    expect(valeurApp(s, "compactAt")).toBe("modele");
    expect(etat(s, {}, null, "contextMax").libelle).toBe("hérité de l'application");
    const projet = ecrire({}, "contextMax", 64000);
    expect(projet).toEqual({ contextMax: 64000 });
    expect(etat(s, projet, agent(), "contextMax").libelle).toBe("hérité du projet");
    const a = ecrire(agent(), "compactAt", 0);
    expect(etat(s, projet, a, "compactAt")).toMatchObject({ valeur: 0, source: "agent", remplace: true });
    expect(overridesOf({ contextMax: 64000, compactAt: 0 })).toEqual({ contextMax: 64000, compactAt: 0 });
    expect(overridesOf({ contextMax: null })).toEqual({});
  });

  it("hérite du délai des observations", () => {
    const s = app({ observationDelay: 1000 });
    expect(etat(s, {}, null, "observationDelay").libelle).toBe("hérité de l'application");
    expect(etat(s, { observationDelay: 300 }, agent(), "observationDelay")).toMatchObject({ valeur: 300, source: "projet" });
    expect(etat(s, {}, agent({ observationDelay: 2000 } as Partial<ProjectAgent>), "observationDelay")).toMatchObject({
      valeur: 2000,
      remplace: true,
    });
    expect(overridesOf({ observationDelay: 400, cpus: null })).toEqual({ observationDelay: 400 });
    expect(overridesOf({ busRate: 10, observationDelay: null })).toEqual({ busRate: 10 });
    expect(etat(app({ busRate: 50 }), {}, agent({ busRate: 5 } as Partial<ProjectAgent>), "busRate")).toMatchObject({
      valeur: 5,
      source: "agent",
    });
  });

  it("hérite du réseau, listes et domaines compris", () => {
    const s = app({ networkLists: ["fournisseur", "npm"], networkAllow: ["exemple.fr"] });
    expect(valeurApp(s, "network")).toBe("allowlist");
    expect(valeurApp(s, "networkLists")).toEqual(["fournisseur", "npm"]);
    expect(etat(s, {}, null, "networkAllow")).toMatchObject({ valeur: ["exemple.fr"], source: "application", remplace: false });
    expect(etat(s, {}, null, "networkAllow").libelle).toBe("hérité de l'application");
    // Une liste vide remplace : ce n'est pas un héritage.
    const projet = ecrire({}, "networkLists", []);
    expect(projet).toEqual({ networkLists: [] });
    expect(etat(s, projet, null, "networkLists")).toMatchObject({ valeur: [], source: "projet", remplace: true });
    expect(etat(s, projet, agent(), "networkLists").libelle).toBe("hérité du projet");
    const a = ecrire(agent(), "network", "unlimited");
    expect(etat(s, projet, a, "network")).toMatchObject({ valeur: "unlimited", source: "agent", remplace: true });
    expect(overridesOf({ graphicApps: "desktop", nestedPodman: false, browser: "off", network: "blocklist", networkLists: [], networkAllow: null, networkBlock: ["x.fr"] })).toEqual({
      browser: "off",
      graphicApps: "desktop",
      nestedPodman: false,
      network: "blocklist",
      networkLists: [],
      networkBlock: ["x.fr"],
    });
    expect(REGLAGES.find((r) => r.cle === "networkLists")?.sorte).toBe("listes");
    expect(REGLAGES.find((r) => r.cle === "networkAllow")?.sorte).toBe("domaines");
  });

  it("ne garde d'un projet que ses réglages remplacés", () => {
    const projet: ProjectInfo = {
        id: "p",
        name: "P",
        createdAt: "",
        updatedAt: "",
        agents: [],
        writeMode: "suggestion",
        containers: null,
        relayLimit: 0,
        cpus: "none",
        memory: 512,
        approvals: { delete: "auto" },
        accent: "#123456",
        archived: true,
        workspace: "copy",
        modelFallback: [],
        fallbackReturn: 0,
        harnessRestarts: 0,
        budget: { cents: 500, period: "week" },
        economyAt: 90,
        economyResume: true,
        voiceEngine: "tool",
        voiceModel: null,
        voiceLanguage: "fr",
        voiceAutoSend: false,
        cardNetwork: "none",
        cardHistory: false,
        codeHistory: 0,
        reserveMinutes: 5,
        dropFolder: "medias",
        imageMaxMb: 2,
        imageMaxCount: 3,
        clipSeconds: 10,
        clipFrames: 6,
        previewFirst: false,
        previewTests: "after",
        previewPending: 2,
        testsGuard: false,
        defectMinutes: 0,
        flowLimit: 4,
        flowStepMinutes: 5,
        flowMinutes: 6,
        flowDepth: 7,
        flowHistory: 8,
        flowVersions: 9,
      };
    expect(overridesOf(projet)).toEqual({
      relayLimit: 0, cpus: "none", memory: 512, approvals: { delete: "auto" }, workspace: "copy",
      modelFallback: [], fallbackReturn: 0, harnessRestarts: 0, budget: { cents: 500, period: "week" }, economyAt: 90, economyResume: true,
      voiceEngine: "tool", voiceLanguage: "fr", voiceAutoSend: false, cardNetwork: "none", cardHistory: false,
      codeHistory: 0, reserveMinutes: 5, dropFolder: "medias", imageMaxMb: 2, imageMaxCount: 3, clipSeconds: 10, clipFrames: 6,
      previewFirst: false, previewTests: "after", previewPending: 2, testsGuard: false, defectMinutes: 0,
      flowLimit: 4, flowStepMinutes: 5, flowMinutes: 6, flowDepth: 7, flowHistory: 8, flowVersions: 9,
    });
    expect(overridesOf({ approvals: {} })).toEqual({});
    expect(overridesOf({})).toEqual({});
  });
});

describe("réglages rangés par thème", () => {
  it("range chaque réglage une fois, sans thème vide", () => {
    for (const niveau of ["projet", "agent"] as const) {
      const themes = parTheme(niveau);
      const cles = themes.flatMap((t) => t.reglages.map((r) => r.reglage.cle));
      expect([...cles].sort()).toEqual(reglagesDe(niveau).map((r) => r.cle).sort());
      expect(themes.every((t) => t.reglages.length > 0)).toBe(true);
    }
    expect(parTheme("projet").map((t) => t.titre)).toEqual([
      "Travail des agents",
      "Quand un agent tombe en panne",
      "Coûts",
      "Conteneurs",
      "Droits des agents",
      "Approbations",
      "Réseau",
      "Cartes et fichiers",
      "Code et terminal",
      "Connaissances",
      "Apprentissage",
      "Dicter",
      "Converser",
      "Lire à voix haute",
      "Images et captures",
      "Versions montrées",
      "Flux",
      "Sauvegardes",
    ]);
    expect(parTheme("agent").map((t) => t.titre)).toEqual([
      "Travail des agents",
      "Quand un agent tombe en panne",
      "Coûts",
      "Conteneurs",
      "Droits des agents",
      "Approbations",
      "Réseau",
      "Cartes et fichiers",
      "Connaissances",
      "Apprentissage",
      "Lire à voix haute",
    ]);
  });

  it("ne répète pas le thème dans le nom court", () => {
    const nom = (cle: Cle) => parTheme("projet").flatMap((t) => t.reglages).find((r) => r.reglage.cle === cle)!.nom;
    expect(nom("approvals.delete")).toBe("Suppressions");
    expect(nom("projectOptions")).toBe("Options ajoutées au projet");
    expect(nom("projectMethods")).toBe("Méthodes du projet");
    expect(nom("sharedMethods")).toBe("Méthodes de tous les projets");
    expect(nom("networkLists")).toBe("Listes cochées");
    expect(nom("voiceModel")).toBe("Modèle");
    expect(nom("voicePause")).toBe("Silence qui finit une demande (secondes)");
    // Ailleurs, ce qui précède « : » dit quelque chose.
    expect(nom("busRate")).toBe("Bus des cartes : événements par seconde et par carte");
    expect(nom("clipSeconds")).toBe("Clip : durée (secondes)");
    expect(nom("network")).toBe("Réseau des conteneurs");
  });

  it("dit en un mot d'où vient la valeur", () => {
    const s = app();
    expect(origine(etat(s, {}, null, "memory"))).toBe("Hérité");
    expect(origine(etat(s, {}, agent(), "memory"))).toBe("Hérité");
    expect(origine(etat(s, { memory: 512 }, null, "memory"))).toBe("Remplacé");
    expect(origine(etat(s, { memory: 512 }, agent(), "memory"))).toBe("Hérité du projet");
  });

  it("met la majuscule d'un choix", () => {
    expect(majuscule("écriture")).toBe("Écriture");
    expect(majuscule("")).toBe("");
  });
});

describe("corpsDuProjet", () => {
  it("reprend tout ce que le projet règle, avec ses nouveaux agents", () => {
    const agents = [{ id: "a", name: "Assistant", harness: "opencode", model: null, effort: null }];
    const nu = { id: "p", name: "P", createdAt: "", updatedAt: "", agents: [] };
    expect(corpsDuProjet(nu, agents)).toEqual({
      agents,
      accent: null,
      extraFolders: [],
      mcpServers: [],
      workdir: null,
      archived: false,
    });
    const dossier = { name: "d", path: "/d", write: false } as never;
    const serveur = { name: "s" } as never;
    const regle = { accent: "#112233", extraFolders: [dossier], mcpServers: [serveur], workdir: "/w", archived: true, relayLimit: 3 };
    expect(corpsDuProjet({ ...nu, ...regle }, agents)).toEqual({ ...regle, agents });
  });
});
