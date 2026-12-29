import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type ExtraFolder, type ServeurMcp, type Settings, actorColor, api, auditQuery, entetes, garderJeton, joindreEcrits, localActor, sessionToken, setLocalName, surNom, wsUrl } from "./api";

beforeEach(() => {
  sessionStorage.clear();
  localStorage.clear();
  history.replaceState(null, "", "/");
});
afterEach(() => vi.unstubAllGlobals());

describe("jeton de session", () => {
  it("le lit dans l'URL, le garde et l'efface de l'adresse", () => {
    history.replaceState(null, "", "/?projet=abc#token=s3cr3t_-X");
    expect(sessionToken()).toBe("s3cr3t_-X");
    expect(location.hash).toBe("");
    expect(location.search).toBe("?projet=abc");
    expect(sessionToken()).toBe("s3cr3t_-X");
  });

  it("est vide sans URL ni mémoire", () => {
    expect(sessionToken()).toBe("");
  });

  it("figure dans l'adresse du WebSocket", () => {
    sessionStorage.setItem("binome.token", "tok");
    expect(wsUrl("p1")).toBe(`ws://${location.host}/ws/projects/p1?token=tok`);
  });

  it("passe en wss quand la page est en https", () => {
    sessionStorage.setItem("binome.token", "tok");
    const loc = { protocol: "https:", host: "exemple:8443" } as Location;
    expect(wsUrl("p1", loc)).toBe("wss://exemple:8443/ws/projects/p1?token=tok");
  });
});

describe("acteur local", () => {
  it("garde le même identifiant dans l'onglet et partage le nom", () => {
    const a = localActor();
    expect(a.id).toMatch(/^h-[0-9a-f-]{8}$/);
    expect(localActor().id).toBe(a.id);
    expect(a).toMatchObject({ name: "Humain", kind: "human" });
    setLocalName("  Maître ");
    expect(localActor().name).toBe("Maître");
    setLocalName("   ");
    expect(localActor().name).toBe("Humain");
    expect(localStorage.getItem("binome.name")).toBe("Humain");
  });

  it("annonce un nouveau nom à qui le suit", () => {
    const dits: string[] = [];
    const arreter = surNom((n) => dits.push(n));
    setLocalName(" Léa");
    arreter();
    setLocalName("Tom");
    expect(dits).toEqual(["Léa"]);
  });

  it("signe chaque requête, en ASCII", () => {
    history.replaceState(null, "", "/#token=j");
    sessionToken();
    setLocalName("Zoé 日");
    const e = entetes();
    expect(e["x-binome-token"]).toBe("j");
    expect(e["x-binome-acteur"]).toMatch(/^[ -~]+$/);
    expect(e["x-binome-acteur"]).toContain("Zo\\u00e9 \\u65e5");
    expect(JSON.parse(e["x-binome-acteur"])).toEqual(localActor());
  });
});

describe("ce que la page a écrit", () => {
  it("part avec chaque requête, tant qu'il y a de quoi attendre", () => {
    let un = "";
    const arreter = [joindreEcrits(() => un), joindreEcrits(() => "p2 7 1")];
    expect(entetes()["x-binome-ecrits"]).toBe("p2 7 1");
    un = "p1 5 3";
    expect(entetes()["x-binome-ecrits"]).toBe("p1 5 3,p2 7 1");
    for (const f of arreter) f();
    expect("x-binome-ecrits" in entetes()).toBe(false);
  });
});

describe("couleur d'acteur", () => {
  it("est stable et dépend de l'identifiant", () => {
    expect(actorColor("a")).toBe(actorColor("a"));
    expect(actorColor("a")).not.toBe(actorColor("b"));
    // Une des huit couleurs de présence des jetons, jamais une couleur en dur.
    expect(actorColor("a")).toMatch(/^var\(--presence-[1-8]\)$/);
    // h = ((97 * 31) + 98) mod 360 = 225 ; 225 mod 8 = 1
    expect(actorColor("ab")).toBe("var(--presence-2)");
    expect(actorColor("")).toBe("var(--presence-1)");
    expect(actorColor("g")).toBe("var(--presence-8)");
    const toutes = new Set(Array.from({ length: 200 }, (_, i) => actorColor(`acteur-${i}`)));
    expect(toutes.size).toBe(8);
  });
});

describe("API HTTP", () => {
  it("envoie le jeton et lit la réponse JSON", async () => {
    sessionStorage.setItem("binome.token", "tok");
    const fetch = vi.fn(async () => new Response(JSON.stringify([{ id: "p" }]), { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    expect(await api.listProjects()).toEqual([{ id: "p" }]);
    const [url, init] = fetch.mock.calls[0] as unknown as [string, RequestInit];
    expect(url).toBe("/api/projects");
    expect(init.headers).toEqual({ "content-type": "application/json", "x-binome-token": "tok", "x-binome-acteur": expect.any(String) });
  });

  it("envoie le nom d'un nouveau projet en POST", async () => {
    const fetch = vi.fn(async () => new Response(JSON.stringify({ id: "p" }), { status: 201 }));
    vi.stubGlobal("fetch", fetch);
    await api.createProject("Sujet");
    const [url, init] = fetch.mock.calls[0] as unknown as [string, RequestInit];
    expect(url).toBe("/api/projects");
    expect(init.method).toBe("POST");
    expect(init.body).toBe(JSON.stringify({ name: "Sujet" }));
  });

  it("accepte une réponse 202 ou 204 sans corps", async () => {
    const fetch = vi.fn(async () => new Response(null, { status: 202 }));
    vi.stubGlobal("fetch", fetch);
    await expect(api.scanHarnesses()).resolves.toBeUndefined();
    const [url, init] = fetch.mock.calls[0] as unknown as [string, RequestInit];
    expect(url).toBe("/api/harnesses/scan");
    expect(init.method).toBe("POST");
    vi.stubGlobal("fetch", vi.fn(async () => new Response(null, { status: 204 })));
    await expect(api.scanHarnesses()).resolves.toBeUndefined();
  });

  it("signale une erreur HTTP avec son code", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => new Response("non", { status: 401 })));
    await expect(api.harnesses()).rejects.toThrow("401 non");
  });

  it("construit les adresses du journal et des harness", async () => {
    const fetch = vi.fn(async () => new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    await api.journal("p1", 7);
    await api.journal("p2");
    await api.connectHarness("opencode");
    await api.harnesses();
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    expect(calls.map((c) => c[0])).toEqual([
      "/api/projects/p1/journal?limit=7",
      "/api/projects/p2/journal?limit=50",
      "/api/harnesses/opencode/connect",
      "/api/harnesses",
    ]);
    expect(calls.map((c) => c[1].method)).toEqual([undefined, undefined, "POST", undefined]);
  });
});

describe("sauvegardes", () => {
  it("liste, sauvegarde, restaure et efface", async () => {
    const fetch = vi.fn(async () => new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    await api.sauvegardes();
    await api.sauvegarder("p1");
    await api.restaurer("p1", "n");
    await api.supprimerSauvegarde("p1", "n");
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    expect(calls.map((c) => [c[0], c[1].method])).toEqual([
      ["/api/sauvegardes", undefined],
      ["/api/projects/p1/sauvegardes", "POST"],
      ["/api/sauvegardes/p1/n/restaurer", "POST"],
      ["/api/sauvegardes/p1/n", "DELETE"],
    ]);
  });
});

describe("coûts et équipe", () => {
  it("lit les coûts d'une période et arrête un sous-agent", async () => {
    const fetch = vi.fn(async () => new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    await api.couts("p1", "week");
    await api.tuerSousAgent("p1", "a2", "Zoé & co");
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    expect(calls.map((c) => [c[0], c[1].method])).toEqual([
      ["/api/projects/p1/couts?periode=week", undefined],
      ["/api/projects/p1/agents/a2?par=Zo%C3%A9%20%26%20co", "DELETE"],
    ]);
  });
});

describe("réglages et suppression", () => {
  it("lit et enregistre les réglages", async () => {
    const fetch = vi.fn(async () => new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    await api.settings();
    const s: Settings = {
      theme: "encre",
      accent: "#ff6b4a",
      harnesses: {},
      defaultHarness: null,
      writeMode: "direct",
      relayLimit: 8,
      subagentLimit: 10,
      containers: "podman",
      extraFolders: [{ path: "/maison/Docs", name: "Docs", write: false }] as ExtraFolder[],
      approvals: { delete: "first" },
      cpus: 2,
      memory: "none",
      machineCores: "auto",
      machineMemory: "auto",
      emergencyShortcut: "Ctrl+Shift+Backspace",
      network: "allowlist",
      networkLists: ["fournisseur"],
      networkAllow: [],
      networkBlock: [],
      browser: "rules",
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
  graphicApps: "card",
  nestedPodman: false,
  projectContainer: false,
  strongBarrier: false,
  terminalPc: false,
  codeDiagnostics: false,
  flowLimit: 3,
  flowStepMinutes: 10,
  flowMinutes: 60,
  flowDepth: 3,
  flowHistory: 50,
  flowVersions: 30,
  captureShortcut: "Ctrl+Alt+C",
    } as const;
    await api.saveSettings(s);
    await api.projectSettings("p1", {
      agents: [{ id: "a", name: "Assistant", harness: "opencode", model: null, effort: null }],
      writeMode: null,
      accent: "#4a9eff",
      extraFolders: [],
      mcpServers: [],
      workdir: "/maison/Travail",
      archived: true,
      cpus: 1,
      approvals: { push: "auto" },
    });
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    expect(calls.map((c) => [c[0], c[1].method])).toEqual([
      ["/api/settings", undefined],
      ["/api/settings", "PUT"],
      ["/api/projects/p1/settings", "PUT"],
    ]);
    expect(JSON.parse(calls[1][1].body as string)).toEqual(s);
    expect(JSON.parse(calls[2][1].body as string).agents[0].id).toBe("a");
    expect(JSON.parse(calls[2][1].body as string).accent).toBe("#4a9eff");
    expect(JSON.parse(calls[2][1].body as string).workdir).toBe("/maison/Travail");
    // Les réglages remplacés partent à plat.
    expect(JSON.parse(calls[2][1].body as string).cpus).toBe(1);
    expect(JSON.parse(calls[2][1].body as string).approvals).toEqual({ push: "auto" });
    expect(JSON.parse(calls[2][1].body as string).archived).toBe(true);
  });

  it("déclenche l'arrêt d'urgence d'un projet ou de toute l'application", async () => {
    const fetch = vi.fn(async () => new Response('{"agents":2,"containers":1}', { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    expect(await api.emergencyStop("p1")).toEqual({ agents: 2, containers: 1 });
    await api.emergencyStop();
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    expect(calls.map((c) => [c[0], c[1].method, JSON.parse(c[1].body as string)])).toEqual([
      ["/api/emergency-stop", "POST", { project: "p1" }],
      ["/api/emergency-stop", "POST", {}],
    ]);
  });

  it("parcourt les dossiers du dossier personnel", async () => {
    const fetch = vi.fn(async () => new Response('{"path":"/m","parent":null,"entries":[]}', { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    expect(await api.folders()).toEqual({ path: "/m", parent: null, entries: [] });
    await api.folders("/m/Mes documents & co");
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    expect(calls.map((c) => c[0])).toEqual([
      "/api/folders",
      "/api/folders?path=%2Fm%2FMes%20documents%20%26%20co",
    ]);
  });

  it("supprime un projet avec la phrase tapée", async () => {
    const fetch = vi.fn(async () => new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetch);
    await expect(api.deleteProject("p1", "supprimer calcul")).resolves.toBeUndefined();
    const [url, init] = fetch.mock.calls[0] as unknown as [string, RequestInit];
    expect(url).toBe("/api/projects/p1");
    expect(init.method).toBe("DELETE");
    expect(JSON.parse(init.body as string)).toEqual({ confirm: "supprimer calcul" });
  });
});

describe("réseau, secrets et journal d'audit", () => {
  it("construit le filtre du journal sans les champs vides", () => {
    expect(auditQuery({})).toBe("");
    expect(auditQuery({ agent: "", kind: "", q: "  " })).toBe("");
    expect(auditQuery({ agent: "a1", kind: "network", q: " github ", before: 42, limit: 10 })).toBe(
      "?agent=a1&kind=network&q=github&before=42&limit=10",
    );
    // Zéro est un vrai numéro.
    expect(auditQuery({ before: 0 })).toBe("?before=0");
    expect(auditQuery({ q: "a&b" })).toBe("?q=a%26b");
  });

  it("appelle les routes du réseau, du coffre et du journal", async () => {
    const fetch = vi.fn(async () => new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    await api.networkLists();
    await api.secrets();
    await api.secrets("p 1");
    await api.putSecret({ project: "p1", name: "JETON", value: "abcd", agents: ["a1"] });
    await api.deleteSecret({ name: "JETON" });
    await api.audit("p1");
    await api.audit("p1", { kind: "tool" });
    await api.handoffs("p1", "a 1");
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    expect(calls.map(([u, i]) => `${i.method ?? "GET"} ${u}`)).toEqual([
      "GET /api/network-lists",
      "GET /api/secrets",
      "GET /api/secrets?project=p%201",
      "PUT /api/secrets",
      "DELETE /api/secrets",
      "GET /api/projects/p1/audit",
      "GET /api/projects/p1/audit?kind=tool",
      "GET /api/projects/p1/handoffs?agent=a%201",
    ]);
    expect(JSON.parse(calls[3][1].body as string)).toEqual({ project: "p1", name: "JETON", value: "abcd", agents: ["a1"] });
    expect(JSON.parse(calls[4][1].body as string)).toEqual({ name: "JETON" });
  });
});

describe("voix", () => {
  it("lit l'état, gère les modèles et les outils", async () => {
    sessionStorage.setItem("binome.token", "tok");
    const fetch = vi.fn(async () => new Response(null, { status: 202 }));
    vi.stubGlobal("fetch", fetch);
    await api.voix();
    await api.voix("p 1");
    await api.scanVoix();
    await api.installModel("whisper-small");
    await api.removeModel("voxtype:ggml-base.en");
    await api.toggleTool("voxtype");
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    expect(calls.map((c) => [c[0], c[1].method])).toEqual([
      ["/api/voix", undefined],
      ["/api/voix?projet=p%201", undefined],
      ["/api/voix/scan", "POST"],
      ["/api/voix/modeles/whisper-small", "POST"],
      ["/api/voix/modeles/voxtype%3Aggml-base.en", "DELETE"],
      ["/api/voix/outils/voxtype/basculer", "POST"],
    ]);
    expect(api.progressUrl()).toBe("/api/voix/modeles/progression?token=tok");
  });

  it("envoie l'enregistrement en WAV et rend le texte", async () => {
    sessionStorage.setItem("binome.token", "tok");
    const fetch = vi.fn(async () => new Response('{"text":"bonjour","heard":true}', { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    const wav = new ArrayBuffer(8);
    await expect(api.transcribe(wav, "p1")).resolves.toEqual({ text: "bonjour", heard: true });
    await api.transcribe(wav);
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    expect(calls[0][0]).toBe("/api/voix/transcrire?projet=p1");
    expect(calls[1][0]).toBe("/api/voix/transcrire");
    expect(calls[0][1]).toEqual({
      method: "POST",
      headers: { "content-type": "audio/wav", "x-binome-token": "tok", "x-binome-acteur": expect.any(String) },
      body: wav,
    });
  });

  it("rend le message du moteur quand la transcription échoue", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => new Response("aucun modèle", { status: 409 })));
    await expect(api.transcribe(new ArrayBuffer(0))).rejects.toThrow(new Error("409 aucun modèle"));
  });
});

describe("lecture à voix haute", () => {
  it("demande le son d'une phrase et peut y renoncer", async () => {
    vi.stubGlobal("sessionStorage", { getItem: () => "tok", setItem: () => {} });
    const fetch = vi.fn(async () => new Response(new Uint8Array([1, 2])));
    vi.stubGlobal("fetch", fetch);
    const { signal } = new AbortController();
    const phrase = { projet: "p1", agent: "a1", texte: "Bonjour." };
    expect((await api.lireVoix(phrase, signal)).byteLength).toBe(2);
    expect(fetch).toHaveBeenCalledExactlyOnceWith("/api/voix/lire", {
      method: "POST",
      headers: { "content-type": "application/json", "x-binome-token": "tok", "x-binome-acteur": expect.any(String) },
      body: JSON.stringify(phrase),
      signal,
    });
  });

  it("rend la raison du moteur", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => new Response("aucune voix", { status: 409 })));
    await expect(api.lireVoix({ texte: "a" })).rejects.toThrow(new Error("409 aucune voix"));
  });
});

describe("entretien et nouvelles", () => {
  it("appelle les routes de l'entretien", async () => {
    const fetch = vi.fn(async (_u: string, _i: RequestInit) => new Response('{"rendus":3}', { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    await api.diagnostic();
    await api.notifications();
    await api.journalTechnique();
    await api.viderJournalTechnique();
    await api.connexion();
    await api.misesAJour();
    await api.verifierMisesAJour();
    await api.choisirVersions("opencode", { "opencode-ai": "1.2.3" });
    await api.place();
    await expect(api.nettoyer("images/x")).resolves.toEqual({ rendus: 3 });
    expect(fetch.mock.calls.map(([u, i]) => [i.method, u, i.body])).toEqual([
      [undefined, "/api/diagnostic", undefined],
      [undefined, "/api/notifications", undefined],
      [undefined, "/api/journal-technique", undefined],
      ["DELETE", "/api/journal-technique", undefined],
      [undefined, "/api/connexion", undefined],
      [undefined, "/api/mises-a-jour", undefined],
      ["POST", "/api/mises-a-jour/verifier", undefined],
      ["PUT", "/api/mises-a-jour/harness/opencode", '{"versions":{"opencode-ai":"1.2.3"}}'],
      [undefined, "/api/place", undefined],
      ["POST", "/api/place/nettoyer", '{"cle":"images/x"}'],
    ]);
  });

  it("s'abonne aux notifications, et dit si l'écran montre Binome", async () => {
    const fetch = vi.fn(async (_u: string, _i: RequestInit) => new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    const a = { adresse: "https://s/1", p256dh: "p", auth: "a" };
    await api.sonnerie.etat();
    await api.sonnerie.abonner(a);
    await api.sonnerie.desabonner("https://s/1");
    await api.sonnerie.essayer("https://s/1");
    api.sonnerie.partir();
    vi.stubGlobal("Notification", Object.assign(class {}, { permission: "granted" }));
    localStorage.setItem("binome.notifications", "1");
    localStorage.setItem("binome.sonnerie", "1");
    const visible = vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
    const devant = vi.spyOn(document, "hasFocus").mockReturnValue(true);
    await api.notifications();
    devant.mockReturnValue(false);
    await api.notifications();
    devant.mockReturnValue(true);
    visible.mockReturnValue("hidden");
    await api.notifications();
    vi.restoreAllMocks();
    localStorage.clear();
    expect(fetch.mock.calls.map(([u, i]) => [i.method, u, i.body, i.keepalive])).toEqual([
      [undefined, "/api/sonnerie", undefined, undefined],
      ["PUT", "/api/sonnerie", JSON.stringify(a), undefined],
      ["DELETE", "/api/sonnerie", '{"adresse":"https://s/1"}', undefined],
      ["POST", "/api/sonnerie/essai", '{"adresse":"https://s/1"}', undefined],
      [undefined, "/api/notifications?regarde=false", undefined, true],
      [undefined, "/api/notifications?regarde=true", undefined, undefined],
      [undefined, "/api/notifications?regarde=false", undefined, undefined],
      [undefined, "/api/notifications?regarde=false", undefined, undefined],
    ]);
  });

  it("quitter la page sans réseau ne dit rien", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => Promise.reject(new TypeError("hors ligne"))));
    expect(api.sonnerie.partir()).toBeUndefined();
    await new Promise((r) => setTimeout(r));
  });

  it("exporte le journal technique en texte, ou dit pourquoi pas", async () => {
    sessionStorage.setItem("binome.token", "tok");
    const fetch = vi.fn(async (_u: string, _i: RequestInit) => new Response("ligne 1\nligne 2", { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    await expect(api.exporterJournalTechnique()).resolves.toBe("ligne 1\nligne 2");
    expect(fetch).toHaveBeenCalledExactlyOnceWith("/api/journal-technique/export", {
      headers: { "x-binome-token": "tok", "x-binome-acteur": expect.any(String) },
    });
    vi.stubGlobal("fetch", vi.fn(async () => new Response("journal éteint", { status: 409 })));
    await expect(api.exporterJournalTechnique()).rejects.toThrow(new Error("409 journal éteint"));
  });

  it("demande ce qui s'est passé sans nos propres gestes, depuis une date s'il y en a une", async () => {
    const fetch = vi.fn(async (_u: string) => new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    setLocalName("Zoé & co");
    const { id } = localActor();
    await api.resume("p1");
    await api.resume("p1", "2026-01-02T03:04:05Z");
    const debut = `/api/projects/p1/resume?moi=${id}&nom=Zo%C3%A9+%26+co`;
    expect(fetch.mock.calls.map(([u]) => u)).toEqual([debut, `${debut}&depuis=2026-01-02T03%3A04%3A05Z`]);
  });
});

describe("jeton d'un autre appareil", () => {
  it("vide tant qu'il n'est pas associé, gardé ensuite", () => {
    localStorage.clear();
    expect(sessionToken({ protocol: "https:" })).toBe("");
    garderJeton("tel");
    expect(sessionToken({ protocol: "https:" })).toBe("tel");
    localStorage.clear();
  });
});

describe("cartes", () => {
  it("appelle les routes d'une carte", async () => {
    sessionStorage.setItem("binome.token", "tok");
    const fetch = vi.fn(async () => new Response(JSON.stringify({ ok: 1 }), { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    await api.carte.adresse("p 1", "c/1", "127.0.0.1:7070", "papier");
    await api.carte.adresse("p1", "c1", "localhost:7070", null, 2);
    await api.carte.erreur("p1", "c1", { message: "x", champ: "js" });
    await api.carte.modifier("p1", "c1", "n1", { texte: "t" });
    await api.carte.demander("p1", "c1", "Combien ?", "Critique");
    await api.carte.versions("p1", "c1");
    await api.carte.version("p1", "c1", 3);
    await api.carte.retour("p1", "c1", 2, "Maître");
    await api.carte.verifierManifeste({ lit: [] });
    await api.carte.emettre("p1", "c1", "projet/brochage", { a: 1 }, "projet");
    await api.carte.emettre("p1", "c1", "x", null);
    await api.carte.ecouter("p1", "c1", "projet/brochage");
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    expect(calls.map((c) => [c[0], c[1].method ?? "GET", c[1].body])).toEqual([
      ["/api/projects/p%201/cartes/c%2F1/adresse?hote=127.0.0.1%3A7070&theme=papier", "GET", undefined],
      ["/api/projects/p1/cartes/c1/adresse?hote=localhost%3A7070&gels=2", "GET", undefined],
      ["/api/projects/p1/cartes/c1/erreurs", "POST", JSON.stringify({ message: "x", champ: "js" })],
      ["/api/projects/p1/cartes/c1/modifier", "POST", JSON.stringify({ element: "n1", champs: { texte: "t" } })],
      ["/api/projects/p1/cartes/c1/demander", "POST", JSON.stringify({ question: "Combien ?", agent: "Critique" })],
      ["/api/projects/p1/cartes/c1/versions", "GET", undefined],
      ["/api/projects/p1/cartes/c1/versions/3", "GET", undefined],
      ["/api/projects/p1/cartes/c1/versions/2/retour", "POST", JSON.stringify({ nom: "Maître" })],
      ["/api/cartes/manifeste", "POST", JSON.stringify({ manifeste: { lit: [] } })],
      ["/api/projects/p1/cartes/c1/emettre", "POST", JSON.stringify({ sujet: "projet/brochage", donnees: { a: 1 }, portee: "projet" })],
      ["/api/projects/p1/cartes/c1/emettre", "POST", JSON.stringify({ sujet: "x", donnees: null })],
      ["/api/projects/p1/cartes/c1/ecouter?sujet=projet%2Fbrochage", "GET", undefined],
    ]);
    expect(calls[0][1].headers).toEqual({ "content-type": "application/json", "x-binome-token": "tok", "x-binome-acteur": expect.any(String) });
  });

  it("appelle les routes du Rust des cartes", async () => {
    const fetch = vi.fn(async () => new Response("null", { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    await expect(api.carte.rust("p 1", "c1")).resolves.toBeNull();
    await api.carte.recompiler("p1", "c1");
    await api.carte.crates();
    await api.carte.cratesPermises("p 1");
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    expect(calls.map((c) => [c[0], c[1].method, c[1].body])).toEqual([
      ["/api/projects/p%201/cartes/c1/rust", "GET", undefined],
      ["/api/projects/p1/cartes/c1/rust", "POST", "{}"],
      ["/api/rust/crates", "GET", undefined],
      ["/api/projects/p%201/rust/crates", "GET", undefined],
    ]);
  });

  it("appelle les routes des fichiers d'une carte", async () => {
    sessionStorage.setItem("binome.token", "tok");
    const fetch = vi.fn(async () => new Response(JSON.stringify({ ok: 1 }), { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    await api.carte.fichiers("p1", "c1", "lire", { chemin: "a b/c.md" });
    await api.carte.fichiers("p1", "c1", "lister", { motif: "**/*.md" });
    await api.carte.proposerFichiers("p1", "c1", "**/*.csv");
    await api.carte.ecrireFichier("p1", "c1", { chemin: "a.txt", texte: "x" });
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    expect(calls.map((c) => [c[0], c[1].method ?? "GET", c[1].body])).toEqual([
      ["/api/projects/p1/cartes/c1/fichiers/lire?chemin=a+b%2Fc.md", "GET", undefined],
      ["/api/projects/p1/cartes/c1/fichiers/lister?motif=**%2F*.md", "GET", undefined],
      ["/api/projects/p1/cartes/c1/fichiers/proposer?motif=**%2F*.csv", "GET", undefined],
      ["/api/projects/p1/cartes/c1/fichiers/ecrire", "POST", JSON.stringify({ chemin: "a.txt", texte: "x" })],
    ]);
  });

  it("dépose le document d'une carte tel quel, et donne son adresse", async () => {
    sessionStorage.setItem("binome.token", "tok");
    const fetch = vi.fn(async () => new Response(JSON.stringify({ document: "e1" }), { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    const contenu = new Blob(["octets"]);
    await expect(api.carte.deposerDocument("p 1", "c1", contenu, "a b.csv", "text/csv")).resolves.toEqual({ document: "e1" });
    await expect(api.carte.urlDocument("p 1", "c1", { document: "e1", nom: "a b", type: "t/x" })).resolves.toEqual({ document: "e1" });
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    expect(calls[0]).toEqual([
      "/api/projects/p%201/cartes/c1/documents/deposer?nom=a+b.csv&type=text%2Fcsv",
      { method: "POST", headers: { "x-binome-token": "tok", "x-binome-acteur": expect.any(String) }, body: contenu },
    ]);
    expect([calls[1][0], calls[1][1].method]).toEqual(["/api/projects/p%201/cartes/c1/documents/url?document=e1&nom=a+b&type=t%2Fx", "GET"]);
    vi.stubGlobal("fetch", vi.fn(async () => new Response("Document trop gros.", { status: 413 })));
    await expect(api.carte.deposerDocument("p1", "c1", contenu, "a", "")).rejects.toThrow(/^Document trop gros\.$/);
    vi.stubGlobal("fetch", vi.fn(async () => new Response("", { status: 502 })));
    await expect(api.carte.deposerDocument("p1", "c1", contenu, "a", "")).rejects.toThrow(/^Erreur 502$/);
  });

  it("dépose un fichier tel quel, avec son nom et sa place", async () => {
    sessionStorage.setItem("binome.token", "tok");
    const fetch = vi.fn(async () => new Response(JSON.stringify({ chemin: "deposes/a.png", carte: "c9" }), { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    const fichier = new Blob(["octets"]);
    await expect(api.deposer("p 1", fichier, "a b.png", { canevas: "root", x: 10.6, y: -3 })).resolves.toEqual({
      chemin: "deposes/a.png",
      carte: "c9",
    });
    await api.deposer("p1", fichier, "c.png");
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    expect(calls[0][0]).toBe("/api/projects/p%201/fichiers/deposer?nom=a+b.png&canevas=root&x=11&y=-3");
    expect(calls[0][1]).toEqual({ method: "POST", headers: { "x-binome-token": "tok", "x-binome-acteur": expect.any(String) }, body: fichier });
    expect(calls[1][0]).toBe("/api/projects/p1/fichiers/deposer?nom=c.png");
    vi.stubGlobal("fetch", vi.fn(async () => new Response("Fichier trop gros : 2,0 Gio au plus.", { status: 413 })));
    await expect(api.deposer("p1", fichier, "g.bin")).rejects.toThrow(/^Fichier trop gros : 2,0 Gio au plus\.$/);
    vi.stubGlobal("fetch", vi.fn(async () => new Response("", { status: 502 })));
    await expect(api.deposer("p1", fichier, "g.bin")).rejects.toThrow(/^Erreur 502$/);
  });

  it("liste, lance et arrête les recettes, et lit leur journal", async () => {
    sessionStorage.setItem("binome.token", "tok");
    const fetch = vi.fn(async (_url: string, _init: RequestInit) => new Response('{"recettes":{}}', { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    await expect(api.recettes.lister("p 1")).resolves.toEqual({ recettes: {} });
    await api.recettes.lancer("p1", "montrer");
    await api.recettes.arreter("p1", "montrer");
    await expect(api.recettes.journal("p1", "montrer")).resolves.toBe('{"recettes":{}}');
    expect(fetch.mock.calls.map(([url]) => url)).toEqual([
      "/api/projects/p%201/recettes",
      "/api/projects/p1/recettes/montrer/lancer",
      "/api/projects/p1/recettes/montrer/arreter",
      "/api/projects/p1/recettes/montrer/journal",
    ]);
    expect(fetch.mock.calls[1][1]).toMatchObject({ method: "POST", body: "{}" });
    expect(fetch.mock.calls[2][1]).toMatchObject({ method: "POST", body: "{}" });
    expect(fetch.mock.calls[3][1]).toEqual({ headers: { "x-binome-token": "tok", "x-binome-acteur": expect.any(String) } });
    await api.recettes.services("p1", "s");
    await api.recettes.journalService("p1", "s", "a b");
    await api.recettes.donnees("p1", "s");
    expect(fetch.mock.calls.slice(4).map(([url, init]) => [url, init.method])).toEqual([
      ["/api/projects/p1/recettes/s/services", undefined],
      ["/api/projects/p1/recettes/s/services/a%20b/journal", undefined],
      ["/api/projects/p1/recettes/s/donnees", "POST"],
    ]);
    vi.stubGlobal("fetch", vi.fn(async () => new Response("Rien de lancé.", { status: 409 })));
    await expect(api.recettes.journal("p1", "montrer")).rejects.toThrow(/^Rien de lancé\.$/);
    vi.stubGlobal("fetch", vi.fn(async () => new Response("", { status: 502 })));
    await expect(api.recettes.journal("p1", "montrer")).rejects.toThrow(/^Erreur 502$/);
  });

  it("teste une version montrée, et lit son journal et son image", async () => {
    sessionStorage.setItem("binome.token", "tok");
    const fetch = vi.fn(async (_url: string, _init: RequestInit) => new Response("tout passe", { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    await expect(api.apercus.journal("p 1", "v1")).resolves.toBe("tout passe");
    expect(fetch.mock.calls[0]).toEqual(["/api/projects/p%201/apercus/v1/journal", { headers: { "x-binome-token": "tok", "x-binome-acteur": expect.any(String) } }]);
    vi.stubGlobal("fetch", vi.fn(async () => new Response("Plus gardé.", { status: 404 })));
    await expect(api.apercus.journal("p1", "v1")).rejects.toThrow(/^Plus gardé\.$/);
    vi.stubGlobal("fetch", vi.fn(async () => new Response("", { status: 502 })));
    await expect(api.apercus.journal("p1", "v1")).rejects.toThrow(/^Erreur 502$/);
    const envois = vi.fn(async (_url: string, _init: RequestInit) => new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", envois);
    await api.apercus.tester("p1", "v1");
    await api.apercus.arreter("p1");
    await api.apercus.accepter("p1", "v1");
    await api.apercus.eprouver("p1", "v1");
    expect(envois.mock.calls.map(([url, init]) => [url, init.method, init.body])).toEqual([
      ["/api/projects/p1/apercus/v1/tester", "POST", "{}"],
      ["/api/projects/p1/apercus/tests/arreter", "POST", "{}"],
      ["/api/projects/p1/apercus/v1/accepter", "POST", "{}"],
      ["/api/projects/p1/apercus/v1/eprouver", "POST", "{}"],
    ]);
    const qualite = vi.fn(async (_url: string) => new Response('{"mesures":[],"bugs":[]}', { status: 200 }));
    vi.stubGlobal("fetch", qualite);
    await expect(api.apercus.qualite("p 1")).resolves.toEqual({ mesures: [], bugs: [] });
    expect(qualite.mock.calls[0][0]).toBe("/api/projects/p%201/qualite");
    expect(api.apercus.image("p1", "v1")).toBe("/api/projects/p1/apercus/v1/image?token=tok");
  });

  it("lance, suit et garde des flux", async () => {
    sessionStorage.setItem("binome.token", "tok");
    const fetch = vi.fn(async (_url: string, _init: RequestInit) => new Response('{"execution":"x"}', { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    const f = { nom: "F", description: "", noeuds: [], liens: [] };
    const exemple = { entree: {}, precedent: null, etapes: {} };
    const moi = { id: "h", name: "Maître", kind: "human" as const };
    await api.flux.verifier("p 1", f);
    await expect(api.flux.lancer("p1", "f1", { a: 1 })).resolves.toEqual({ execution: "x" });
    await api.flux.deCarte("p1", "c1", "Tri", { a: 1 });
    await api.flux.rechercher("p1", "c1", "Recherche", { a: 1 }, true);
    await api.flux.essayer("p1", "f1", "e1", exemple);
    await api.flux.valider("p1", "f1", moi);
    await api.flux.executions("p1");
    await api.flux.executions("p1", "f1");
    await api.flux.recit("p1", "x");
    await api.flux.arreter("p1", "x");
    await api.flux.relancer("p1", "x", { depuis: "e1", effets: true, pas: false });
    await api.flux.lancer("p1", "f1", {}, true);
    await api.flux.avancer("p1", "x", { etape: "e1" });
    await api.flux.avancer("p1", "x", { tout: true });
    await api.flux.repondre("p1", "x", "e1", { ok: true });
    await api.flux.adresse("p1", "f1");
    await api.flux.creerAdresse("p1", "f1");
    await api.flux.retirerAdresse("p1", "f1");
    await api.flux.versions("p1", "f1");
    await api.flux.version("p1", "f1", 3);
    await api.flux.revenir("p1", "f1", 3, moi);
    await api.flux.modeles("p1");
    await api.flux.garder("p1", "f1", "commun");
    const p = "/api/projects/p1/flux";
    expect(fetch.mock.calls.map(([url, i]) => [i.method, url, i.body && JSON.parse(i.body as string)])).toEqual([
      ["POST", "/api/projects/p%201/flux/verifier", f],
      ["POST", `${p}/f1/lancer`, { entree: { a: 1 } }],
      ["POST", "/api/projects/p1/cartes/c1/flux", { nom: "Tri", entree: { a: 1 } }],
      ["POST", "/api/projects/p1/cartes/c1/flux", { nom: "Recherche", entree: { a: 1 }, web: true }],
      ["POST", `${p}/f1/etapes/e1/essayer`, exemple],
      ["POST", `${p}/f1/valider`, moi],
      ["GET", `${p}/executions`, undefined],
      ["GET", `${p}/executions?flux=f1`, undefined],
      ["GET", `${p}/executions/x`, undefined],
      ["POST", `${p}/executions/x/arreter`, {}],
      ["POST", `${p}/executions/x/relancer`, { depuis: "e1", effets: true, pas: false }],
      ["POST", `${p}/f1/lancer`, { entree: {}, pas: true }],
      ["POST", `${p}/executions/x/avancer`, { etape: "e1" }],
      ["POST", `${p}/executions/x/avancer`, { tout: true }],
      ["POST", `${p}/executions/x/repondre`, { etape: "e1", valeur: { ok: true } }],
      ["GET", `${p}/f1/adresse`, undefined],
      ["POST", `${p}/f1/adresse`, {}],
      ["DELETE", `${p}/f1/adresse`, undefined],
      ["GET", `${p}/f1/versions`, undefined],
      ["GET", `${p}/f1/versions/3`, undefined],
      ["POST", `${p}/f1/versions/3/retour`, moi],
      ["GET", `${p}/modeles`, undefined],
      ["POST", `${p}/modeles`, { flux: "f1", niveau: "commun" }],
    ]);
  });

  it("propose, définit et photographie les recettes d'un projet", async () => {
    sessionStorage.setItem("binome.token", "tok");
    const fetch = vi.fn(async (_url: string, _init: RequestInit) => new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetch);
    await api.recettes.proposer("p 1");
    await api.recettes.proposer("p1", "web");
    await api.recettes.definir("p1", "a b", { commande: "node s.js", dossier: "web", port: 3000 });
    expect(fetch.mock.calls.map(([url, init]) => [url, init.method, init.body])).toEqual([
      ["/api/projects/p%201/recettes/proposer", "POST", "{}"],
      ["/api/projects/p1/recettes/proposer", "POST", '{"dossier":"web"}'],
      ["/api/projects/p1/recettes/a%20b", "PUT", '{"commande":"node s.js","dossier":"web","port":3000}'],
    ]);

    const image = vi.fn(async (_url: string, _init: RequestInit) => new Response("octets", { status: 200 }));
    vi.stubGlobal("fetch", image);
    await expect((await api.recettes.capture("p1", "montrer", "telephone")).text()).resolves.toBe("octets");
    expect(image.mock.calls[0]).toEqual([
      "/api/projects/p1/recettes/montrer/capture?taille=telephone",
      { method: "POST", headers: { "x-binome-token": "tok", "x-binome-acteur": expect.any(String) } },
    ]);
    vi.stubGlobal("fetch", vi.fn(async () => new Response("Aucun navigateur.", { status: 409 })));
    await expect(api.recettes.capture("p1", "montrer", "telephone")).rejects.toThrow(/^Aucun navigateur\.$/);
    vi.stubGlobal("fetch", vi.fn(async () => new Response("", { status: 502 })));
    await expect(api.recettes.capture("p1", "montrer", "telephone")).rejects.toThrow(/^Erreur 502$/);
  });

  it("envoie et relit les images et les captures", async () => {
    sessionStorage.setItem("binome.token", "tok");
    const image = { id: "i 1.png", name: "a.png", mime: "image/png", size: 6 };
    const fetch = vi.fn(async () => new Response(JSON.stringify(image), { status: 201 }));
    vi.stubGlobal("fetch", fetch);
    const octets = new Blob(["octets"]);
    await expect(api.images.ajouter("p 1", octets, "a b.png")).resolves.toEqual(image);
    await expect(api.images.reglages("p 1")).resolves.toEqual(image);
    await expect((await api.images.lire("p1", "i 1.png")).text()).resolves.toBe(JSON.stringify(image));
    await api.images.lireCapture("p1", "c 1.png");
    await api.images.retirerCapture("p1", "c 1.png");
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    const entetes = { "x-binome-token": "tok", "x-binome-acteur": expect.any(String) };
    expect(calls).toEqual([
      ["/api/projects/p%201/images?nom=a+b.png", { method: "POST", headers: entetes, body: octets }],
      ["/api/projects/p%201/images", { headers: entetes }],
      ["/api/projects/p1/images/i%201.png", { headers: entetes }],
      ["/api/projects/p1/captures/c%201.png", { headers: entetes }],
      ["/api/projects/p1/captures/c%201.png", { method: "DELETE", headers: entetes }],
    ]);
    vi.stubGlobal("fetch", vi.fn(async () => new Response("Image trop lourde : 5 Mo au plus.", { status: 413 })));
    await expect(api.images.ajouter("p1", octets, "a")).rejects.toThrow(/^Image trop lourde : 5 Mo au plus\.$/);
    vi.stubGlobal("fetch", vi.fn(async () => new Response("", { status: 502 })));
    await expect(api.images.lire("p1", "a")).rejects.toThrow(/^Erreur 502$/);
  });

  it("appelle les routes des modèles", async () => {
    const fetch = vi.fn(async () => new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    const m = { niveau: "projet", id: "m 1" };
    await api.modeles.lister("p 1");
    await api.modeles.enregistrer("p1", { carte: "c1", nom: "N", description: "", niveau: "projet" });
    await api.modeles.effacer("p1", m);
    await api.modeles.poser("p1", m, { canevas: "root", x: 1, y: 2 });
    await api.modeles.regler("p1", "c1", { maj: true });
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    expect(calls.map((c) => [c[1].method, c[0], c[1].body])).toEqual([
      [undefined, "/api/projects/p%201/modeles", undefined],
      ["POST", "/api/projects/p1/modeles", '{"carte":"c1","nom":"N","description":"","niveau":"projet"}'],
      ["DELETE", "/api/projects/p1/modeles/projet/m%201", undefined],
      ["POST", "/api/projects/p1/modeles/projet/m%201/poser", '{"canevas":"root","x":1,"y":2}'],
      ["POST", "/api/projects/p1/cartes/c1/modele", '{"maj":true}'],
    ]);
  });

  it("lit la consigne de Binome", async () => {
    const fetch = vi.fn(async (_: string) => new Response(JSON.stringify({ texte: "Travaille bien." }), { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    await expect(api.consigneAgents()).resolves.toBe("Travaille bien.");
    expect(fetch.mock.calls[0][0]).toBe("/api/consigne-agents");
  });

  it("rend la dernière valeur d'un sujet écouté", async () => {
    const derniere = { sujet: "x", horodatage: 3 };
    vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify({ derniere }), { status: 200 })));
    await expect(api.carte.ecouter("p1", "c1", "x")).resolves.toEqual(derniere);
  });

  it("relit un sujet, pose une question et y répond", async () => {
    const reponses = [{ derniere: null, historique: [{ sujet: "x" }] }, { donnees: 3 }, { prise: true }, { prise: false }];
    const fetch = vi.fn(async () => new Response(JSON.stringify(reponses.shift()), { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    await expect(api.carte.historique("p1", "c1", "projet/x", 5)).resolves.toEqual([{ sujet: "x" }]);
    await expect(api.carte.appeler("p1", "c1", "x", 1, { delai: 500 })).resolves.toBe(3);
    await api.carte.repondre("p1", "c1", 7, { donnees: 2 });
    await api.carte.repondre("p1", "c1", 7, { erreur: "non" });
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    expect(calls.map((c) => [c[0], c[1].body])).toEqual([
      ["/api/projects/p1/cartes/c1/ecouter?sujet=projet%2Fx&historique=5", undefined],
      ["/api/projects/p1/cartes/c1/appeler", JSON.stringify({ sujet: "x", donnees: 1, delai: 500 })],
      ["/api/projects/p1/cartes/c1/repondre", JSON.stringify({ appel: 7, donnees: 2 })],
      ["/api/projects/p1/cartes/c1/repondre", JSON.stringify({ appel: 7, erreur: "non" })],
    ]);
  });

  it("garde une note d'une carte dans la mémoire du projet", async () => {
    const fetch = vi.fn(async () => new Response(JSON.stringify({ id: "n1" }), { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    await expect(api.carte.retenir("p1", "c1", { titre: "T", texte: "x" })).resolves.toEqual({ id: "n1" });
    expect(fetch).toHaveBeenCalledWith(
      "/api/projects/p1/cartes/c1/retenir",
      expect.objectContaining({ method: "POST", body: JSON.stringify({ titre: "T", texte: "x" }) }),
    );
  });

  it("rend le message du moteur tel quel, sans son code", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => new Response("L'humain a refusé : x.", { status: 403 })));
    await expect(api.carte.modifier("p1", "c1", "n1", {})).rejects.toThrow(/^L'humain a refusé : x\.$/);
    vi.stubGlobal("fetch", vi.fn(async () => new Response("", { status: 503 })));
    await expect(api.carte.adresse("p1", "c1", "h", null)).rejects.toThrow(/^Erreur 503$/);
    vi.stubGlobal("fetch", vi.fn(async () => new Response(null, { status: 204 })));
    await expect(api.carte.demander("p1", "c1", "q")).resolves.toBeUndefined();
    // Un 200 sans corps (retour à une version) aussi.
    vi.stubGlobal("fetch", vi.fn(async () => new Response("", { status: 200 })));
    await expect(api.carte.retour("p1", "c1", 1, "M")).resolves.toBeUndefined();
  });

  it("essaie un serveur MCP, et s'arrête sur demande", async () => {
    const fetch = vi.fn(async () => new Response('{"outils":[]}', { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    const serveur = { name: "perceuse" } as ServeurMcp;
    const { signal } = new AbortController();
    await expect(api.essayerServeur(serveur, "p1", signal)).resolves.toEqual({ outils: [] });
    const [url, init] = fetch.mock.calls[0] as unknown as [string, RequestInit];
    expect([init.method, url, init.body]).toEqual(["POST", "/api/serveurs-mcp/essai", '{"serveur":{"name":"perceuse"},"projet":"p1"}']);
    expect(init.signal).toBe(signal);
  });
});

describe("les gestes sur les agents et les tournois", () => {
  afterEach(() => vi.unstubAllGlobals());
  it("chacun part à son adresse, avec ce qu'il demande", async () => {
    const fetch = vi.fn(async () => new Response('{"agent":"B"}', { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    const p = { consigne: "x", coureurs: [], juge: "", seul: false };
    await api.pauserAgent("p", "a", true);
    await api.premierModele("p", "a");
    await api.instantane("p", "a");
    await expect(api.repartir("p", "h", true)).resolves.toEqual({ agent: "B" });
    await api.tournoi.lancer("p", "k/1", p);
    await api.tournoi.arreter("p", "k");
    await api.tournoi.choisir("p", "k", "c", "sceau");
    const calls = fetch.mock.calls as unknown as [string, RequestInit][];
    expect(calls.map(([url, o]) => [o.method, url, o.body && JSON.parse(o.body as string)])).toEqual([
      ["POST", "/api/projects/p/agents/a/pause", { pause: true }],
      ["POST", "/api/projects/p/agents/a/premier-modele", undefined],
      ["POST", "/api/projects/p/agents/a/instantane", undefined],
      ["POST", "/api/projects/p/handoffs/h/repartir", { nouveau: true }],
      ["POST", "/api/projects/p/tournois/k%2F1", p],
      ["DELETE", "/api/projects/p/tournois/k", undefined],
      ["POST", "/api/projects/p/tournois/k/choisir", { coureur: "c", sceau: "sceau" }],
    ]);
  });
});
