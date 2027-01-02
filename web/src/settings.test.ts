import { describe, expect, it, vi } from "vitest";

import type { ConfigOption, Harness, ProjectAgent, Settings } from "./api";
import * as T from "./settings";

const settings = (): Settings => ({
  theme: "system",
  harnesses: {},
  defaultHarness: null,
  writeMode: "direct",
  relayLimit: 8,
  containers: "auto",
  accent: null,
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
  updateCheck: "daily",
  harnessVersions: {},
  journalSize: 5,
  shortcuts: {},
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
});

const harness = (id: string, options: ConfigOption[] = []): Harness => ({
  id,
  name: id,
  vendor: "",
  path: `/bin/${id}`,
  version: null,
  acp: { program: id, args: [] },
  enabled: true,
  status: {
    state: "ready",
    handshake: {
      protocolVersion: 1,
      agentName: id,
      agentVersion: null,
      authMethods: [],
      capabilities: null,
      options,
    },
  },
});

describe("phrase de suppression", () => {
  it("reprend le premier mot du nom, comme le moteur", () => {
    expect(T.deletePhrase("Calcul quantique")).toBe("supprimer calcul");
    expect(T.deletePhrase("  Été 2026 !")).toBe("supprimer été");
    expect(T.deletePhrase("!!!")).toBe("supprimer projet");
  });

  it("ignore la casse et les espaces en trop", () => {
    expect(T.confirmsDelete("Calcul quantique", "  Supprimer   CALCUL ")).toBe(true);
    expect(T.confirmsDelete("Calcul quantique", "supprimer")).toBe(false);
    expect(T.confirmsDelete("Calcul quantique", "supprimer quantique")).toBe(false);
  });
});

describe("réglages des harness", () => {
  it("un harness sans préférence est actif", () => {
    expect(T.harnessPrefs(settings(), "codex")).toEqual({ enabled: true, model: null, effort: null });
  });

  it("modifie les préférences d'un harness sans toucher l'original", () => {
    const s = settings();
    const next = T.withHarnessPrefs(s, "codex", { enabled: false });
    expect(next.harnesses.codex).toEqual({ enabled: false, model: null, effort: null });
    expect(s.harnesses).toEqual({});
    const again = T.withHarnessPrefs(next, "codex", { model: "gpt" });
    expect(again.harnesses.codex).toEqual({ enabled: false, model: "gpt", effort: null });
  });

  it("désactiver le harness par défaut le retire du défaut", () => {
    const s = { ...settings(), defaultHarness: "codex" };
    expect(T.withHarnessPrefs(s, "codex", { enabled: false }).defaultHarness).toBeNull();
    expect(T.withHarnessPrefs(s, "codex", { enabled: true }).defaultHarness).toBe("codex");
    expect(T.withHarnessPrefs(s, "opencode", { enabled: false }).defaultHarness).toBe("codex");
  });

  it("lit les options de modèle et d'effort d'un harness prêt", () => {
    const model = { id: "m", name: "Modèle", category: "model", currentValue: "a", values: [{ value: "a", name: "A" }] };
    const effort = { id: "e", name: "Effort", category: "thought_level", currentValue: "low", values: [] };
    const h = harness("opencode", [model, effort]);
    expect(T.optionOf(h, "model")).toBe(model);
    expect(T.optionOf(h, "thought_level")).toBe(effort);
    expect(T.optionOf(h, "mode")).toBeUndefined();
    expect(T.optionOf({ ...h, status: { state: "detected" } }, "model")).toBeUndefined();
  });
});

describe("les autres options d'un harness", () => {
  const o = (id: string, category: string | null, ...values: string[]) => ({ id, name: id, category, currentValue: values[0], values: values.map((v) => ({ value: v, name: v })) });
  const h = (...options: ReturnType<typeof o>[]) => ({ status: { state: "ready", handshake: { options } } }) as unknown as Harness;

  it("laisse le modèle, l'effort, le mode plan et ce qui n'a pas de choix", () => {
    const vues = T.autresOptions(
      h(o("model", "model", "a", "b"), o("effort", "thought_level", "a", "b"), o("mode", "mode", "libre", "demande", "plan"), o("collaboration", "collaboration_mode", "default", "plan"), o("vitesse", null, "off", "plan")),
    );
    expect(vues.map((x) => [x.id, x.values.map((v) => v.value)])).toEqual([
      ["mode", ["libre", "demande"]],
      ["vitesse", ["off", "plan"]],
    ]);
    expect(T.autresOptions(undefined)).toEqual([]);
    expect(T.autresOptions({ status: { state: "detected" } } as unknown as Harness)).toEqual([]);
  });

  it("change une option sans toucher aux autres", () => {
    expect(T.withOption(undefined, "mode", "libre")).toEqual({ mode: "libre" });
    expect(T.withOption({ mode: "libre", vitesse: "off" }, "mode", "demande")).toEqual({ mode: "demande", vitesse: "off" });
    expect(T.withOption({ mode: "libre", vitesse: "off" }, "mode", null)).toEqual({ vitesse: "off" });
  });
});

describe("agents d'un projet", () => {
  const pa = (id: string, name: string, h = "opencode"): ProjectAgent => ({ id, name, harness: h, model: null, effort: null });
  const list: ProjectAgent[] = [pa("a", "Assistant"), { ...pa("b", "Critique"), model: "m" }];

  it("nomme un nouvel agent sans doublon", () => {
    expect(T.nextAgentName([])).toBe("Assistant");
    expect(T.nextAgentName(list)).toBe("Assistant 2");
    expect(T.nextAgentName([...list, pa("c", "assistant 2")])).toBe("Assistant 3");
  });

  it("un harness peut fournir plusieurs agents, chacun avec les préférences du harness", () => {
    const s = T.withHarnessPrefs(settings(), "opencode", { model: "x", effort: "high" });
    let n = 0;
    const id = () => `n${++n}`;
    const one = T.addAgent(list, "opencode", s, id);
    const two = T.addAgent(one, "opencode", s, id);
    expect(two.slice(2)).toEqual([
      { id: "n1", name: "Assistant 2", harness: "opencode", model: "x", effort: "high" },
      { id: "n2", name: "Assistant 3", harness: "opencode", model: "x", effort: "high" },
    ]);
    expect(list).toHaveLength(2);
    const conseil = { harness: "codex", model: "m", effort: null };
    const role = { id: "r", name: " Relecteur ", prompt: "", advised: conseil };
    // Le modèle conseillé vaut pour son harness, pas pour un autre.
    expect(T.addAgent([], "codex", s, id, role)[0]).toMatchObject({ name: "Relecteur", role: "r", harness: "codex", model: "m" });
    expect(T.addAgent([], "opencode", s, id, role)[0]).toMatchObject({ name: "Relecteur", role: "r", harness: "opencode", model: "x" });
    expect(T.addAgent([], "codex", s, id, { ...role, advised: undefined })[0]).toMatchObject({ role: "r", harness: "codex" });
    expect(T.addAgent([], "codex", settings())[0].id).toMatch(/^[0-9a-f-]{36}$/);
  });

  it("refuse un nom vide ou déjà pris, comme le moteur", () => {
    expect(T.agentNameError(list, "a", "Rédacteur")).toBeNull();
    expect(T.agentNameError(list, "a", " assistant ")).toBeNull();
    expect(T.agentNameError(list, "a", "   ")).toBe("un agent doit avoir un nom");
    expect(T.agentNameError(list, "a", " CRITIQUE")).toBe("deux agents s'appellent « critique »");
  });

  it("retire, modifie et met un agent en premier (par défaut)", () => {
    expect(T.removeAgent(list, "a").map((a) => a.id)).toEqual(["b"]);
    expect(T.updateAgent(list, "a", { effort: "low", name: "Rédacteur" })[0]).toEqual({
      ...pa("a", "Rédacteur"),
      effort: "low",
    });
    expect(T.updateAgent(list, "a", { effort: "low" })[1]).toBe(list[1]);
    expect(T.makeDefaultAgent(list, "b").map((a) => a.id)).toEqual(["b", "a"]);
    expect(T.makeDefaultAgent(list, "z")).toBe(list);
  });

  it("remplace un agent tout entier, réglage hérité compris", () => {
    const withCpus = T.updateAgent(list, "a", { cpus: 2 });
    const { cpus: _, ...sans } = withCpus[0];
    const replaced = T.replaceAgent(withCpus, sans);
    expect(replaced[0]).toEqual(pa("a", "Assistant"));
    expect("cpus" in replaced[0]).toBe(false);
    expect(replaced[1]).toBe(withCpus[1]);
    expect(T.replaceAgent(list, { ...pa("z", "Z") })).toEqual(list);
  });
});

describe("thème", () => {
  it("pose Encre ou Papier sur la page, ou le retire pour suivre le système", () => {
    T.applyTheme("encre");
    expect(document.documentElement.dataset.theme).toBe("encre");
    T.applyTheme("papier");
    expect(document.documentElement.dataset.theme).toBe("papier");
    T.applyTheme("system");
    expect(document.documentElement.dataset.theme).toBeUndefined();
  });

  it("lit encore les anciennes valeurs clair et sombre", () => {
    expect(T.normalizeTheme("dark")).toBe("encre");
    expect(T.normalizeTheme("light")).toBe("papier");
    for (const t of ["encre", "papier", "system"] as const) expect(T.normalizeTheme(t)).toBe(t);
    expect(T.normalizeTheme("rose")).toBe("system");
    expect(T.normalizeTheme(null)).toBe("system");
    T.applyTheme("dark");
    expect(document.documentElement.dataset.theme).toBe("encre");
  });

  it("garde le dernier thème pour l'appliquer dès le chargement suivant", () => {
    localStorage.removeItem("binome.theme");
    expect(T.cachedTheme()).toBe("system");
    T.applyTheme("papier");
    expect(localStorage.getItem("binome.theme")).toBe("papier");
    expect(T.cachedTheme()).toBe("papier");
    localStorage.setItem("binome.theme", "light");
    expect(T.cachedTheme()).toBe("papier");
    T.applyTheme("system");
    expect(T.cachedTheme()).toBe("system");
  });

  it("propose Système, Encre et Papier", () => {
    expect(T.THEME_CHOICES).toEqual([
      { value: "system", label: "Système" },
      { value: "encre", label: "Encre (sombre)" },
      { value: "papier", label: "Papier (clair)" },
    ]);
  });
});

describe("libellés des choix", () => {
  it("affiche le nom d'un modèle ou d'un effort, sinon sa valeur", () => {
    const model = { id: "m", name: "Modèle", category: "model", currentValue: "a", values: [{ value: "a", name: "Modèle A" }] };
    const h = harness("x", [model]);
    expect(T.choiceName(h, "model", "a")).toBe("Modèle A");
    expect(T.choiceName(h, "model", "z")).toBe("z");
    expect(T.choiceName(undefined, "model", "a")).toBe("a");
    expect(T.choiceName(h, "model", null)).toBeNull();
  });
});

describe("withRelayLimit", () => {
  it("garde un entier d'au moins 1", () => {
    expect(T.withRelayLimit(settings(), 3).relayLimit).toBe(3);
    expect(T.withRelayLimit(settings(), 1).relayLimit).toBe(1);
    expect(T.withRelayLimit(settings(), 0).relayLimit).toBe(1);
    expect(T.withRelayLimit(settings(), -4).relayLimit).toBe(1);
    expect(T.withRelayLimit(settings(), 2.7).relayLimit).toBe(2);
  });

  it("ignore une saisie vide ou invalide", () => {
    expect(T.withRelayLimit(settings(), Number.NaN)).toEqual(settings());
  });

  it("ne touche pas au reste", () => {
    const s = { ...settings(), theme: "encre" as const };
    expect(T.withRelayLimit(s, 5)).toEqual({ ...s, relayLimit: 5 });
  });
});

describe("conteneurs", () => {
  it("propose les quatre choix, automatique d'abord", () => {
    expect(T.CONTAINER_CHOICES).toEqual([
      { value: "auto", label: "Automatique (Podman, sinon Docker)" },
      { value: "podman", label: "Podman" },
      { value: "docker", label: "Docker" },
      { value: "off", label: "Sur le PC, sans conteneur" },
    ]);
    expect(T.CONTAINER_CHOICES[0].value).toBe(T.DEFAULT_CONTAINERS);
    expect(T.DEFAULT_CONTAINERS).toBe("auto");
  });

  it("change le choix sans toucher l'original ni le reste", () => {
    const s = { ...settings(), relayLimit: 3, defaultHarness: "codex" };
    const next = T.withContainers(s, "docker");
    expect(next).toEqual({ ...s, containers: "docker" });
    expect(s.containers).toBe("auto");
    expect(T.withContainers(next, "off").containers).toBe("off");
  });

  it("dit quels moteurs sont détectés", () => {
    expect(T.containerStatus([])).toBe("Aucun moteur de conteneurs détecté");
    expect(T.containerStatus([{ kind: "podman", path: "/usr/bin/podman" }])).toBe("Podman détecté : /usr/bin/podman");
    expect(T.containerStatus([{ kind: "docker", path: "/usr/bin/docker" }])).toBe("Docker détecté : /usr/bin/docker");
    expect(
      T.containerStatus([
        { kind: "podman", path: "/usr/bin/podman" },
        { kind: "docker", path: "/usr/bin/docker" },
      ]),
    ).toBe("Podman détecté : /usr/bin/podman ; Docker détecté : /usr/bin/docker");
  });
});

describe("withBusRate", () => {
  it("garde un entier d'événements par seconde entre 1 et 1000", () => {
    expect(T.withBusRate(settings(), 20).busRate).toBe(20);
    expect(T.withBusRate(settings(), 1).busRate).toBe(1);
    expect(T.withBusRate(settings(), 0).busRate).toBe(1);
    expect(T.withBusRate(settings(), 1000).busRate).toBe(1000);
    expect(T.withBusRate(settings(), 1001).busRate).toBe(1000);
    expect(T.withBusRate(settings(), 7.9).busRate).toBe(7);
  });

  it("ignore une saisie vide ou non finie, et ne touche pas au reste", () => {
    expect(T.withBusRate(settings(), Number.NaN)).toEqual(settings());
    expect(T.withBusRate(settings(), -Infinity)).toEqual(settings());
    const s = { ...settings(), theme: "encre" as const };
    expect(T.withBusRate(s, 5)).toEqual({ ...s, busRate: 5 });
  });
});

describe("withDropFolder", () => {
  it("garde le dossier saisi, sans les blancs autour", () => {
    expect(T.withDropFolder(settings(), "  medias/recus ").dropFolder).toBe("medias/recus");
    const s = { ...settings(), theme: "encre" as const };
    expect(T.withDropFolder(s, "x")).toEqual({ ...s, dropFolder: "x" });
  });

  it("ignore une saisie vide : le moteur garde le dossier précédent", () => {
    expect(T.withDropFolder(settings(), "   ")).toEqual(settings());
    expect(T.withDropFolder(settings(), "")).toEqual(settings());
  });
});

describe("withObservationDelay", () => {
  it("garde un entier de millisecondes entre 100 ms et une heure", () => {
    expect(T.withObservationDelay(settings(), 300).observationDelay).toBe(300);
    expect(T.withObservationDelay(settings(), 100).observationDelay).toBe(100);
    expect(T.withObservationDelay(settings(), 99).observationDelay).toBe(100);
    expect(T.withObservationDelay(settings(), 3_600_000).observationDelay).toBe(3_600_000);
    expect(T.withObservationDelay(settings(), 3_600_001).observationDelay).toBe(3_600_000);
    expect(T.withObservationDelay(settings(), 1500.7).observationDelay).toBe(1500);
  });

  it("ignore une saisie vide ou non finie, et ne touche pas au reste", () => {
    expect(T.withObservationDelay(settings(), Number.NaN)).toEqual(settings());
    expect(T.withObservationDelay(settings(), Infinity)).toEqual(settings());
    const s = { ...settings(), theme: "encre" as const };
    expect(T.withObservationDelay(s, 500)).toEqual({ ...s, observationDelay: 500 });
  });
});

describe("agents de passage", () => {
  const ag = (id: string, extra: object = {}) => ({ id, name: id, harness: "h", model: null, effort: null, ...extra });
  const list = [ag("a"), ag("b"), ag("s", { spawnedBy: "flux:9", basedOn: "b" })];

  it("makeDefaultAgent n'en met pas un en tête", () => {
    expect(T.makeDefaultAgent(list, "s")).toBe(list);
    expect(T.makeDefaultAgent(list, "b").map((a) => a.id)).toEqual(["b", "a", "s"]);
  });

  it("compare les listes par leurs ids, dans l'ordre", () => {
    expect(T.sameIds(list, list.map((a) => ({ ...a, name: "autre" })))).toBe(true);
    expect(T.sameIds(list, list.slice(0, 2))).toBe(false);
    expect(T.sameIds(list.slice(0, 2), list)).toBe(false);
    expect(T.sameIds(list, [list[1], list[0], list[2]])).toBe(false);
    expect(T.sameIds([], [])).toBe(true);
  });

  it("dit d'où il vient", () => {
    expect(T.agentRole(list, list[2])).toBe("créé par un flux");
    expect(T.agentRole(list, ag("t", { spawnedBy: "flux:tournoi-k" }))).toBe("dans un tournoi");
    expect(T.agentRole(list, list[0])).toBeNull();
    expect(T.agentRole(list, ag("u", { spawnedBy: null }))).toBeNull();
    // Un sous-agent d'avant les fils est un agent comme les autres.
    expect(T.agentRole(list, ag("v", { spawnedBy: "a" }))).toBeNull();
  });
});

describe("travaux en parallèle", () => {
  const defaut = (harness: string, model: string | null) => T.instancesParDefaut({ harness, model });

  it("quatre fils à la fois, un seul pour un modèle que sert le PC", () => {
    expect(defaut("claude-code", "opus")).toBe(4);
    expect(defaut("claude-code", "ollama/qwen")).toBe(4);
    expect(defaut("opencode", "anthropic/claude-opus-5-5")).toBe(4);
    for (const serveur of ["omarchy", "ollama", "lm-studio", "llama-cpp", "lmstudio", "llama.cpp"]) {
      expect(defaut(serveur, "qwen3.8-27b"), serveur).toBe(1);
      expect(defaut("opencode", `${serveur}/qwen3.8-27b`), serveur).toBe(1);
    }
    expect(defaut("pi", "ollama/hf.co/a/b")).toBe(1);
  });

  it("un modèle distant relayé par Ollama, ou pas encore choisi, n'est pas local", () => {
    expect(defaut("ollama", "gpt-oss:120b-cloud")).toBe(4);
    expect(defaut("pi", "ollama/glm:cloud")).toBe(4);
    expect(defaut("pi", "ollama/cloudy")).toBe(1);
    for (const m of [null, ""]) expect(defaut("ollama", m)).toBe(4);
    for (const m of [null, "ollama", "ollama/"]) expect(defaut("opencode", m)).toBe(4);
  });

  it("lit un entier d'au moins 1 ; vide : le défaut", () => {
    expect(["3", " 1 ", "0", "-4", "2,4", "5000"].map(T.lireInstances)).toEqual([3, 1, 1, 1, 2, 1000]);
    expect(["", "  ", "deux"].map(T.lireInstances)).toEqual([null, null, null]);
  });
});

describe("effort permis", () => {
  const annonces = ["bas", "moyen", "haut"];
  const plage = (min: string | null, max: string | null, strict = false) => ({ min, max, strict });

  it("change une borne ou la règle, sans toucher au reste", () => {
    expect(T.withEfforts(undefined, { min: "bas" }, annonces)).toEqual(plage("bas", null));
    expect(T.withEfforts(null, { max: "haut" }, annonces)).toEqual(plage(null, "haut"));
    expect(T.withEfforts(plage("bas", null, true), { max: "moyen" }, annonces)).toEqual(plage("bas", "moyen", true));
    expect(T.withEfforts(plage("bas", "bas"), { strict: true }, annonces)).toEqual(plage("bas", "bas", true));
  });

  it("sans borne, il n'y a plus de plage", () => {
    expect(T.withEfforts(plage("bas", null, true), { min: null }, annonces)).toBeNull();
    expect(T.withEfforts(plage("bas", "haut"), { min: null }, annonces)).toEqual(plage(null, "haut"));
  });

  it("une borne qui passe l'autre l'emmène : la plage n'est jamais vide", () => {
    expect(T.withEfforts(plage("bas", "moyen"), { min: "haut" }, annonces)).toEqual(plage("haut", "haut"));
    expect(T.withEfforts(plage("moyen", "haut"), { max: "bas" }, annonces)).toEqual(plage("bas", "bas"));
    expect(T.withEfforts(plage("bas", "haut"), { min: "haut" }, annonces)).toEqual(plage("haut", "haut"));
    expect(T.withEfforts(plage("bas", "moyen"), { min: "moyen" }, annonces)).toEqual(plage("moyen", "moyen"));
  });

  it("range les efforts connus comme le moteur, quel que soit l'ordre annoncé", () => {
    const connus = ["none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra"];
    const envers = [...connus].reverse();
    for (let i = 1; i < connus.length; i++) {
      expect(T.withEfforts(plage(connus[i - 1], null), { max: connus[i] }, envers)).toEqual(plage(connus[i - 1], connus[i]));
      expect(T.withEfforts(plage(connus[i], null), { max: connus[i - 1] }, envers)).toEqual(plage(connus[i - 1], connus[i - 1]));
    }
    // Un nom propre au harness : l'ordre qu'il annonce, pour les deux.
    expect(T.withEfforts(plage("low", null), { max: "turbo" }, ["turbo", "low"])).toEqual(plage("turbo", "turbo"));
    expect(T.withEfforts(plage("turbo", null), { max: "low" }, ["low", "turbo"])).toEqual(plage("low", "low"));
  });

  it("ne déplace rien quand l'une des bornes n'est plus annoncée", () => {
    expect(T.withEfforts(plage("parti", null), { max: "bas" }, annonces)).toEqual(plage("parti", "bas"));
    expect(T.withEfforts(plage(null, "parti"), { min: "haut" }, annonces)).toEqual(plage("haut", "parti"));
  });
});

describe("écritures en série", () => {
  it("chaque appel attend la fin du précédent, dans l'ordre, et rend son résultat", async () => {
    const journal: string[] = [];
    const fins: (() => void)[] = [];
    const ecrire = T.enSerie(async (n: number) => {
      journal.push(`début ${n}`);
      await new Promise<void>((r) => fins.push(r));
      journal.push(`fin ${n}`);
      return n * 10;
    });
    const a = ecrire(1);
    const b = ecrire(2);
    await Promise.resolve();
    await Promise.resolve();
    expect(journal).toEqual(["début 1"]);
    fins[0]();
    expect(await a).toBe(10);
    await new Promise((r) => setTimeout(r, 0));
    expect(journal).toEqual(["début 1", "fin 1", "début 2"]);
    fins[1]();
    expect(await b).toBe(20);
  });

  it("un échec ne bloque pas les écritures suivantes", async () => {
    const ecrire = T.enSerie(async (n: number) => {
      if (n === 1) throw new Error("refusé");
      return n;
    });
    const a = ecrire(1);
    const b = ecrire(2);
    await expect(a).rejects.toThrow("refusé");
    expect(await b).toBe(2);
  });
});

describe("absenceOption", () => {
  it("dit pourquoi rien n'est proposé", () => {
    const h = harness("opencode");
    const dans = (status: Harness["status"]) => T.absenceOption({ ...h, status });
    expect(T.absenceOption(undefined)).toBe("Absent de ce PC");
    expect(dans({ state: "detected" })).toBe("Non connecté");
    expect(dans({ state: "connecting" })).toBe("Connexion…");
    expect(dans({ state: "failed", message: "x" })).toBe("Injoignable");
    expect(T.absenceOption(h)).toBe("Aucun choix proposé");
  });
});

describe("creerRelecture", () => {
  const attente = <R>() => {
    let finir!: (r: R) => void;
    const promesse = new Promise<R>((ok) => (finir = ok));
    return { promesse, finir };
  };

  it("pose ce que le moteur a gardé, et rend ce que l'écriture rend", async () => {
    const r = T.creerRelecture();
    const poser = vi.fn();
    expect(await r.pendant(async () => "écrit")).toBe("écrit");
    await r.relire(async () => "gardé", poser);
    expect(poser).toHaveBeenCalledExactlyOnceWith("gardé");
  });

  it("jette une lecture qu'un changement a dépassée, même déjà enregistré", async () => {
    const r = T.creerRelecture();
    const poser = vi.fn();
    const lue = attente<string>();
    const fin = r.relire(() => lue.promesse, poser);
    await r.pendant(async () => {});
    lue.finir("d'avant");
    await fin;
    expect(poser).not.toHaveBeenCalled();
  });

  it("ne lit pas tant qu'un changement est en route, et lit après un refus", async () => {
    const r = T.creerRelecture();
    const poser = vi.fn();
    const lire = vi.fn(async () => "gardé");
    const envoi = attente<void>();
    const ecriture = r.pendant(() => envoi.promesse);
    await r.relire(lire, poser);
    expect(lire).not.toHaveBeenCalled();
    envoi.finir();
    await ecriture;
    await expect(r.pendant(() => Promise.reject(new Error("refus")))).rejects.toThrow("refus");
    await r.relire(lire, poser);
    expect(poser).toHaveBeenCalledExactlyOnceWith("gardé");
  });
});
