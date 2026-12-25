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
  valeurApp,
} from "./heritage";

const app = (patch: Partial<Settings> = {}): Settings => ({
  theme: "system",
  accent: null,
  harnesses: {},
  defaultHarness: null,
  writeMode: "direct",
  relayLimit: 8,
  containers: "auto",
  subagentLimit: 10,
  extraFolders: [],
  approvals: {},
  cpus: "auto",
  memory: "auto",
  emergencyShortcut: "Ctrl+Shift+Backspace",
  network: "allowlist",
  networkLists: ["fournisseur"],
  networkAllow: [],
  networkBlock: [],
  browser: "rules",
  secrets: [],
  observationDelay: 1000,
  busRate: 50,
  voiceEngine: "binome",
  voiceModel: "auto",
  voiceLanguage: "auto",
  voiceAutoSend: false,
  voicePause: 1000,
    voiceDelay: 800,
    voiceCondenser: "",
    voiceBusy: "wait",
    voiceSensitivity: "normal",
    voiceWords: { stop: ["stop"], wait: [], cancel: [] },
    voiceShortcut: "Ctrl+Space",
  modelsDir: null,
  cardNetwork: "ask",
  cardHistory: true,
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
    let o: Overrides = ecrire({}, "writeMode", "suggestion");
    expect(o).toEqual({ writeMode: "suggestion" });
    o = ecrire(o, "approvals.delete", "first");
    o = ecrire(o, "approvals.push", "auto");
    expect(lire(o, "approvals.delete")).toBe("first");
    expect(lire(o, "writeMode")).toBe("suggestion");
    expect(lire(o, "cpus")).toBeUndefined();
    expect(lire(undefined, "cpus")).toBeUndefined();
    expect(lire(undefined, "approvals.delete")).toBeUndefined();
    // Une clé longue n'est pas prise pour une catégorie.
    expect(lire(ecrire({}, "subagentLimit", 3), "subagentLimit")).toBe(3);
    expect(ecrire({}, "subagentLimit", 3)).toEqual({ subagentLimit: 3 });
    // Hériter retire la valeur ; sans catégorie, plus d'objet `approvals`.
    o = ecrire(o, "approvals.delete", undefined);
    expect(o.approvals).toEqual({ push: "auto" });
    o = ecrire(o, "approvals.push", undefined);
    expect("approvals" in o).toBe(false);
    o = ecrire(o, "writeMode", undefined);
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
      libelle: "hérité de l'application (2048 Mo)",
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
      libelle: "hérité du projet (aucune limite)",
    });
    expect(etat(s, { memory: "none" }, agent({ memory: 512 }), "memory").libelle).toBe("remplacé");
    expect(etat(s, {}, agent(), "approvals.delete").libelle).toBe("hérité de l'application (demander à chaque fois)");
  });

  it("affiche chaque valeur en mots", () => {
    expect(afficher("cpus", "auto")).toBe("automatique (moitié des cœurs)");
    expect(afficher("cpus", "none")).toBe("aucune limite");
    expect(afficher("cpus", 1)).toBe("1 cœur");
    expect(afficher("cpus", 3)).toBe("3 cœurs");
    expect(afficher("memory", "auto")).toBe("automatique (4 Go)");
    expect(afficher("memory", 512)).toBe("512 Mo");
    expect(afficher("writeMode", "suggestion")).toBe("suggestion à accepter");
    expect(afficher("containers", "off")).toBe("Sur le PC, sans conteneur");
    expect(afficher("approvals.push", "first")).toBe("demander la première fois");
    expect(afficher("relayLimit", 8)).toBe("8");
    // Une valeur inconnue s'affiche telle quelle.
    expect(afficher("writeMode", "autre")).toBe("autre");
    expect(afficher("inconnu" as Cle, "x")).toBe("x");
    expect(afficher("voiceEngine", "tool")).toBe("par l'outil de dictée du PC");
    expect(afficher("voiceModel", "auto")).toBe("automatique (le premier installé)");
    expect(afficher("voiceModel", "whisper-small")).toBe("whisper-small");
    expect(afficher("voiceCondenser", "")).toBe("aucun (texte exact)");
    expect(afficher("voiceCondenser", "ollama/x")).toBe("ollama/x");
    expect(afficher("voiceLanguage", "fr")).toBe("français");
    expect(afficher("voiceLanguage", "auto")).toBe("détectée");
    expect(afficher("voiceAutoSend", true)).toBe("oui");
    expect(afficher("voiceAutoSend", false)).toBe("non");
  });

  it("hérite la voix de l'application, et un « non » du projet la remplace", () => {
    const s = app({ voiceAutoSend: true, voiceLanguage: "fr" });
    expect(valeurApp(s, "voiceAutoSend")).toBe(true);
    expect(valeurApp(s, "voiceModel")).toBe("auto");
    expect(etat(s, {}, null, "voiceLanguage")).toEqual({ valeur: "fr", source: "application", remplace: false, libelle: "hérité de l'application (français)" });
    const projet = ecrire({}, "voiceAutoSend", false);
    expect(projet).toEqual({ voiceAutoSend: false });
    expect(lire(projet, "voiceAutoSend")).toBe(false);
    expect(etat(s, projet, null, "voiceAutoSend")).toEqual({ valeur: false, source: "projet", remplace: true, libelle: "remplacé" });
    expect(etat(s, projet, agent(), "voiceAutoSend").libelle).toBe("hérité du projet (non)");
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
      { cle: "writeMode", libelle: "Écriture des agents", agent: true, sorte: "choix", choix: [
        { valeur: "direct", libelle: "directe, annulable" },
        { valeur: "suggestion", libelle: "suggestion à accepter" },
      ] },
      { cle: "containers", libelle: "Conteneurs", agent: true, sorte: "choix", choix: [
        { valeur: "auto", libelle: "Automatique (Podman, sinon Docker)" },
        { valeur: "podman", libelle: "Podman" },
        { valeur: "docker", libelle: "Docker" },
        { valeur: "off", libelle: "Sur le PC, sans conteneur" },
      ] },
      { cle: "relayLimit", libelle: "Échanges entre agents avant pause", agent: false, sorte: "nombre", min: 1 },
      { cle: "subagentLimit", libelle: "Sous-agents par agent", agent: true, sorte: "nombre", min: 0 },
      { cle: "cpus", libelle: "Processeurs par conteneur", agent: true, sorte: "limite", min: 1 },
      { cle: "memory", libelle: "Mémoire par conteneur (Mo)", agent: true, sorte: "limite", min: 64 },
      approbation("approvals.permission", "Approbation : demandes du harness"),
      approbation("approvals.delete", "Approbation : suppressions"),
      approbation("approvals.push", "Approbation : push Git"),
      approbation("approvals.network", "Approbation : accès réseau nouveau"),
      approbation("approvals.flow", "Approbation : flux créés par un agent"),
      approbation("approvals.card", "Approbation : écritures des cartes"),
      { cle: "network", libelle: "Réseau des conteneurs", agent: true, sorte: "choix", choix: [
        { valeur: "allowlist", libelle: "liste blanche : domaines cochés" },
        { valeur: "blocklist", libelle: "liste noire : sauf les bloqués" },
        { valeur: "unlimited", libelle: "illimité : réseau du PC" },
      ] },
      { cle: "networkLists", libelle: "Réseau : listes cochées", agent: true, sorte: "listes" },
      { cle: "networkAllow", libelle: "Réseau : domaines autorisés", agent: true, sorte: "domaines" },
      { cle: "networkBlock", libelle: "Réseau : domaines bloqués", agent: true, sorte: "domaines" },
      { cle: "browser", libelle: "Navigateur des agents", agent: true, sorte: "choix", choix: [
        { valeur: "rules", libelle: "règles du réseau, un site nouveau se demande" },
        { valeur: "open", libelle: "tout Internet, sauf le PC et le réseau local" },
        { valeur: "off", libelle: "pas de navigateur" },
      ] },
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
      { cle: "voiceAutoSend", libelle: "Voix : envoi automatique", agent: false, sorte: "case" },
      { cle: "voicePause", libelle: "Conversation : silence qui finit une demande (ms)", agent: false, sorte: "nombre", min: 300 },
      { cle: "voiceDelay", libelle: "Conversation : délai pour annuler l'envoi (ms)", agent: false, sorte: "nombre", min: 0 },
      { cle: "voiceCondenser", libelle: "Conversation : condenseur", agent: false, sorte: "condenseur" },
      { cle: "voiceBusy", libelle: "Conversation : pendant le travail d'un agent", agent: false, sorte: "choix", choix: [
              { valeur: "wait", libelle: "attendre la fin de son tour" },
              { valeur: "interrupt", libelle: "l'interrompre" },
            ] },
      { cle: "voiceSensitivity", libelle: "Conversation : sensibilité du micro", agent: false, sorte: "choix", choix: [
              { valeur: "low", libelle: "faible (lieu bruyant)" },
              { valeur: "normal", libelle: "normale" },
              { valeur: "high", libelle: "forte (voix basse)" },
            ] },
      { cle: "cardNetwork", libelle: "Réseau des cartes", agent: false, sorte: "choix", choix: [
        { valeur: "ask", libelle: "carte par carte" },
        { valeur: "all", libelle: "toutes les cartes" },
        { valeur: "none", libelle: "aucune" },
      ] },
      { cle: "cardHistory", libelle: "Historique du code des cartes", agent: false, sorte: "case" },
      { cle: "dropFolder", libelle: "Dossier des fichiers déposés", agent: false, sorte: "texte" },
      { cle: "backupEvery", libelle: "Sauvegarde automatique toutes les (heures)", agent: false, sorte: "nombre", min: 0 },
      { cle: "backupFiles", libelle: "Sauvegarder les fichiers du projet", agent: false, sorte: "case" },
      { cle: "imageMaxMb", libelle: "Taille d'une image (Mo)", agent: false, sorte: "nombre", min: 1 },
      { cle: "imageMaxCount", libelle: "Images par message", agent: false, sorte: "nombre", min: 1 },
      { cle: "clipSeconds", libelle: "Clip : durée (secondes)", agent: false, sorte: "nombre", min: 1 },
      { cle: "clipFrames", libelle: "Clip : images gardées", agent: false, sorte: "nombre", min: 2 },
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
    expect(agentSeul.length).toBe(projet.length - 19);
    // C'est l'humain qui dépose.
    expect(agentSeul).not.toContain("dropFolder");
    // Les cartes sont celles du projet.
    expect(agentSeul.filter((c) => c.startsWith("card"))).toEqual([]);
    expect(projet).toEqual([
      "writeMode",
      "containers",
      "relayLimit",
      "subagentLimit",
      "cpus",
      "memory",
      "approvals.permission",
      "approvals.delete",
      "approvals.push",
      "approvals.network",
      "approvals.flow",
      "approvals.card",
      "network",
      "networkLists",
      "networkAllow",
      "networkBlock",
      "browser",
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
      "cardNetwork",
      "cardHistory",
      "dropFolder",
      "backupEvery",
      "backupFiles",
      "imageMaxMb",
      "imageMaxCount",
      "clipSeconds",
      "clipFrames",
    ]);
  });

  it("hérite des réglages des cartes", () => {
    const s = app();
    expect(valeurApp(s, "cardNetwork")).toBe("ask");
    expect(valeurApp(s, "cardHistory")).toBe(true);
    expect(afficher("cardNetwork", "all")).toBe("toutes les cartes");
    expect(etat(s, { cardHistory: false }, null, "cardHistory")).toMatchObject({ valeur: false, remplace: true });
    expect(etat(s, {}, null, "cardNetwork").libelle).toBe("hérité de l'application (carte par carte)");
    expect(valeurApp(s, "dropFolder")).toBe("deposes");
    expect(etat(s, {}, null, "dropFolder").libelle).toBe("hérité de l'application (deposes)");
    expect(etat(s, { dropFolder: "medias" }, null, "dropFolder")).toMatchObject({ valeur: "medias", remplace: true });
  });

  it("hérite des réglages des sauvegardes", () => {
    const s = app();
    expect(etat(s, {}, null, "backupEvery").libelle).toBe("hérité de l'application (24 h)");
    expect(afficher("backupEvery", 0)).toBe("jamais");
    expect(etat(s, { backupEvery: 0 }, null, "backupEvery")).toMatchObject({ valeur: 0, remplace: true });
    expect(etat(s, { backupFiles: false }, null, "backupFiles")).toMatchObject({ valeur: false, remplace: true });
    expect(overridesOf({ backupEvery: 0, backupFiles: false })).toEqual({ backupEvery: 0, backupFiles: false });
  });

  it("hérite du contexte, dont la valeur de l'application dépend du modèle", () => {
    const s = app();
    expect(valeurApp(s, "contextMax")).toBe("modele");
    expect(valeurApp(s, "compactAt")).toBe("modele");
    expect(afficher("contextMax", "modele")).toBe("selon le modèle");
    expect(afficher("compactAt", "modele")).toBe("selon le modèle (80 % par défaut)");
    expect(afficher("contextMax", 32000)).toBe("32\u202f000 jetons");
    expect(afficher("compactAt", 70)).toBe("70 %");
    expect(afficher("compactAt", 0)).toBe("jamais");
    expect(etat(s, {}, null, "contextMax").libelle).toBe("hérité de l'application (selon le modèle)");
    const projet = ecrire({}, "contextMax", 64000);
    expect(projet).toEqual({ contextMax: 64000 });
    expect(etat(s, projet, agent(), "contextMax").libelle).toBe("hérité du projet (64\u202f000 jetons)");
    const a = ecrire(agent(), "compactAt", 0);
    expect(etat(s, projet, a, "compactAt")).toMatchObject({ valeur: 0, source: "agent", remplace: true });
    expect(overridesOf({ contextMax: 64000, compactAt: 0 })).toEqual({ contextMax: 64000, compactAt: 0 });
    expect(overridesOf({ contextMax: null })).toEqual({});
  });

  it("hérite du délai des observations", () => {
    const s = app({ observationDelay: 1000 });
    expect(etat(s, {}, null, "observationDelay").libelle).toBe("hérité de l'application (1000)");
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
    expect(etat(s, {}, null, "networkAllow").libelle).toBe("hérité de l'application (exemple.fr)");
    // Une liste vide remplace : ce n'est pas un héritage.
    const projet = ecrire({}, "networkLists", []);
    expect(projet).toEqual({ networkLists: [] });
    expect(etat(s, projet, null, "networkLists")).toMatchObject({ valeur: [], source: "projet", remplace: true });
    expect(etat(s, projet, agent(), "networkLists").libelle).toBe("hérité du projet (aucun)");
    const a = ecrire(agent(), "network", "unlimited");
    expect(etat(s, projet, a, "network")).toMatchObject({ valeur: "unlimited", source: "agent", remplace: true });
    expect(afficher("network", "blocklist")).toBe("liste noire : sauf les bloqués");
    expect(afficher("networkBlock", ["a.fr", "b.fr"])).toBe("a.fr, b.fr");
    expect(overridesOf({ browser: "off", network: "blocklist", networkLists: [], networkAllow: null, networkBlock: ["x.fr"] })).toEqual({
      browser: "off",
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
        subagentLimit: 2,
        cpus: "none",
        memory: 512,
        approvals: { delete: "auto" },
        accent: "#123456",
        archived: true,
        voiceEngine: "tool",
        voiceModel: null,
        voiceLanguage: "fr",
        voiceAutoSend: false,
        cardNetwork: "none",
        cardHistory: false,
        dropFolder: "medias",
        imageMaxMb: 2,
        imageMaxCount: 3,
        clipSeconds: 10,
        clipFrames: 6,
      };
    expect(overridesOf(projet)).toEqual({
      writeMode: "suggestion", relayLimit: 0, subagentLimit: 2, cpus: "none", memory: 512, approvals: { delete: "auto" },
      voiceEngine: "tool", voiceLanguage: "fr", voiceAutoSend: false, cardNetwork: "none", cardHistory: false,
      dropFolder: "medias", imageMaxMb: 2, imageMaxCount: 3, clipSeconds: 10, clipFrames: 6,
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
      "Conteneurs",
      "Approbations",
      "Réseau",
      "Cartes et fichiers",
      "Dictée",
      "Conversation continue",
      "Images et captures",
      "Sauvegardes",
    ]);
    expect(parTheme("agent").map((t) => t.titre)).toEqual([
      "Travail des agents",
      "Conteneurs",
      "Approbations",
      "Réseau",
      "Cartes et fichiers",
    ]);
  });

  it("ne répète pas le thème dans le nom court", () => {
    const nom = (cle: Cle) => parTheme("projet").flatMap((t) => t.reglages).find((r) => r.reglage.cle === cle)!.nom;
    expect(nom("approvals.delete")).toBe("Suppressions");
    expect(nom("networkLists")).toBe("Listes cochées");
    expect(nom("voiceModel")).toBe("Modèle");
    expect(nom("voicePause")).toBe("Silence qui finit une demande (ms)");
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
