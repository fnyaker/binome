import { describe, expect, it } from "vitest";

import {
  ChatMessage,
  ChatState,
  Channel,
  ContextItem,
  Permission,
  PermissionOption,
  agentStateLabel,
  applyChat,
  channelMessages,
  channelRecipients,
  agentDe,
  cleInstance,
  filDe,
  completeMention,
  contextFromSelection,
  contextPreview,
  defaultChannelName,
  dejaLus,
  unreadCounts,
  emptyChat,
  hasRejectOption,
  insertMention,
  mentionsIn,
  recipients,
} from "./chat";

const msg = (id: string, over: Partial<ChatMessage> = {}): ChatMessage => ({
  id,
  channel: "fil",
  authorId: "a1",
  authorName: "Assistant",
  authorKind: "agent",
  text: "",
  thought: "",
  at: "2026-01-01T10:00:00Z",
  status: "streaming",
  activities: [],
  context: [],
  ...over,
});
const perm = (requestId: string): Permission => ({
  requestId,
  agentId: "a1",
  messageId: "m1",
  title: "Écrire",
  options: [{ optionId: "ok", name: "Autoriser", kind: "allow_once" }],
});
const withMsgs = (...ms: ChatMessage[]): ChatState => ({ ...emptyChat(), messages: ms });

describe("applyChat", () => {
  it("garde le compteur des changements en attente, même quand l'historique revient", () => {
    let s = applyChat(emptyChat(), { type: "pending", counts: { a1: 2, a2: 0 } });
    expect(s.pending).toEqual({ a1: 2, a2: 0 });
    s = applyChat(s, { type: "history", messages: [], agents: [], permissions: [] });
    expect(s.pending).toEqual({ a1: 2, a2: 0 });
    s = applyChat(s, { type: "pending", counts: { a1: 0 } });
    expect(s.pending).toEqual({ a1: 0 });
  });

  it("part d'un état vide", () => {
    expect(emptyChat()).toEqual({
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
  });

  it("suit qui lit les images, agent par agent", () => {
    let s = applyChat(emptyChat(), {
      type: "history",
      messages: [],
      agents: [
        { agentId: "a1", state: "idle", detail: null, images: true },
        { agentId: "a2", state: "idle", detail: null },
      ],
      permissions: [],
    });
    expect(s.images).toEqual({ a1: true, a2: null });
    s = applyChat(s, { type: "agentImages", agentId: "a2", images: false });
    expect(s.images).toEqual({ a1: true, a2: false });
    s = applyChat(s, { type: "agentImages", agentId: "a1", images: null });
    expect(s.images).toEqual({ a1: null, a2: false });
  });

  it("suit les captures en attente ; après une reconnexion, on ne sait plus", () => {
    const capture = { id: "c1.png", name: "capture.png", mime: "image/png", size: 3 };
    let s = applyChat(emptyChat(), { type: "captures", captures: [capture] });
    expect(s.captures).toEqual([capture]);
    s = applyChat(s, { type: "pending", counts: {} });
    expect(s.captures).toEqual([capture]);
    s = applyChat(s, { type: "history", messages: [], agents: [], permissions: [] });
    expect(s.captures).toBeUndefined();
  });

  it("history remplace tout", () => {
    const before: ChatState = {
      ...emptyChat(),
      channels: [chan("vieux", ["a1"])],
      messages: [msg("old")],
      agents: { x: { state: "idle", detail: null } },
      permissions: [perm("r0")],
    };
    const after = applyChat(before, {
      type: "history",
      messages: [msg("m1"), msg("m2")],
      agents: [{ agentId: "a1", state: "thinking", detail: "d" }],
      permissions: [perm("r1")],
    });
    expect(after.messages.map((m) => m.id)).toEqual(["m1", "m2"]);
    expect(after.agents).toEqual({ a1: { state: "thinking", detail: "d" } });
    expect(after.permissions.map((p) => p.requestId)).toEqual(["r1"]);
  });

  it("message ajoute dans l'ordre d'arrivée", () => {
    let s = applyChat(emptyChat(), { type: "message", message: msg("m2") });
    s = applyChat(s, { type: "message", message: msg("m1") });
    expect(s.messages.map((m) => m.id)).toEqual(["m2", "m1"]);
  });

  it("message remplace par id sans changer l'ordre", () => {
    const s0 = withMsgs(msg("m1"), msg("m2"));
    const s = applyChat(s0, { type: "message", message: msg("m1", { text: "fin", status: "done" }) });
    expect(s.messages.map((m) => m.id)).toEqual(["m1", "m2"]);
    expect(s.messages[0].text).toBe("fin");
    expect(s.messages[1]).toBe(s0.messages[1]);
  });

  it("chunk ajoute au texte ou à la réflexion", () => {
    let s = withMsgs(msg("m1", { text: "Sa", thought: "Hm" }), msg("m2"));
    s = applyChat(s, { type: "chunk", messageId: "m1", kind: "text", text: "lut" });
    s = applyChat(s, { type: "chunk", messageId: "m1", kind: "thought", text: "m" });
    expect(s.messages[0].text).toBe("Salut");
    expect(s.messages[0].thought).toBe("Hmm");
    expect(s.messages[1].text).toBe("");
    expect(s.messages[1].thought).toBe("");
  });

  it("chunk et activity sur un message inconnu sont ignorés", () => {
    const s0 = withMsgs(msg("m1"));
    expect(applyChat(s0, { type: "chunk", messageId: "zz", kind: "text", text: "x" })).toEqual(s0);
    expect(
      applyChat(s0, { type: "activity", messageId: "zz", activity: { kind: "tool", id: "t", title: "T", status: "pending" } }),
    ).toEqual(s0);
  });

  it("activity ajoute puis remplace par id", () => {
    const tool = (status: "pending" | "completed") => ({ kind: "tool" as const, id: "t1", title: "Lecture", status });
    let s = withMsgs(msg("m1"), msg("m2"));
    s = applyChat(s, { type: "activity", messageId: "m1", activity: tool("pending") });
    s = applyChat(s, {
      type: "activity",
      messageId: "m1",
      activity: { kind: "plan", id: "plan", entries: [{ content: "a", status: "pending" }] },
    });
    s = applyChat(s, { type: "activity", messageId: "m1", activity: tool("completed") });
    expect(s.messages[0].activities.map((a) => a.id)).toEqual(["t1", "plan"]);
    expect(s.messages[0].activities[0]).toMatchObject({ status: "completed" });
    expect(s.messages[1].activities).toEqual([]);
  });

  it("suit la pause et le modèle de secours de chaque agent", () => {
    let s = applyChat(emptyChat(), {
      type: "history",
      messages: [],
      agents: [
        { agentId: "a1", state: "idle", detail: null, pause: "human", fallback: "fort" },
        { agentId: "a2", state: "idle", detail: null },
      ],
      permissions: [],
    });
    expect(s.pauses).toEqual({ a1: "human", a2: null });
    expect(s.fallbacks).toEqual({ a1: "fort", a2: null });
    s = applyChat(s, { type: "agentPause", agentId: "a2", pause: "human" });
    s = applyChat(s, { type: "agentPause", agentId: "a1", pause: null });
    s = applyChat(s, { type: "agentFallback", agentId: "a1", model: null });
    s = applyChat(s, { type: "agentFallback", agentId: "a2", model: "x" });
    expect(s.pauses).toEqual({ a1: null, a2: "human" });
    expect(s.fallbacks).toEqual({ a1: null, a2: "x" });
  });

  it("agentState remplace l'état d'un agent", () => {
    let s = applyChat(emptyChat(), { type: "agentState", agentId: "a1", state: "starting", detail: null });
    s = applyChat(s, { type: "agentState", agentId: "a2", state: "error", detail: "boum" });
    s = applyChat(s, { type: "agentState", agentId: "a1", state: "idle", detail: null });
    expect(s.agents).toEqual({
      a1: { state: "idle", detail: null },
      a2: { state: "error", detail: "boum" },
    });
  });

  it("agents garde la liste d'agents du projet sans toucher au reste", () => {
    const base = applyChat(emptyChat(), { type: "agentState", agentId: "a1", state: "idle", detail: null });
    const liste = [{ id: "a1", name: "A", harness: "h", model: null, effort: null }];
    const s = applyChat(base, { type: "agents", agents: liste });
    expect(s.roster).toEqual(liste);
    expect(s.agents).toEqual(base.agents);
    expect(base.roster).toBeUndefined();
  });

  it("permission ajoute (sans doublon), permissionDone retire", () => {
    let s = applyChat(emptyChat(), { type: "permission", ...perm("r1") });
    s = applyChat(s, { type: "permission", ...perm("r2") });
    s = applyChat(s, { type: "permission", ...perm("r1") });
    expect(s.permissions.map((p) => p.requestId)).toEqual(["r1", "r2"]);
    expect(s.permissions[0]).toEqual(perm("r1"));
    s = applyChat(s, { type: "permissionDone", requestId: "r1" });
    expect(s.permissions.map((p) => p.requestId)).toEqual(["r2"]);
  });
});

const agents = [
  { id: "a1", name: "Assistant" },
  { id: "a2", name: "Le Critique" },
  { id: "a3", name: "Le" },
];

describe("contexte et commandes des agents", () => {
  const ctx = { used: 1200, max: 200000, compactAt: 80, estimated: false };
  const compact = { name: "compact", description: "Compacte", hint: null };

  it("history donne le contexte et les commandes de chaque agent", () => {
    const s = applyChat(
      { ...emptyChat(), contexts: { x: ctx }, commands: { x: [compact] } },
      {
        type: "history",
        messages: [],
        agents: [
          { agentId: "a1", state: "idle", detail: null, context: ctx, commands: [compact] },
          { agentId: "a2", state: "idle", detail: null },
        ],
        permissions: [],
      },
    );
    expect(s.contexts).toEqual({ a1: ctx, a2: null });
    expect(s.commands).toEqual({ a1: [compact], a2: [] });
    expect(s.agents).toEqual({ a1: { state: "idle", detail: null }, a2: { state: "idle", detail: null } });
  });

  it("context et commands remplacent ceux d'un agent sans toucher aux autres", () => {
    let s = applyChat(emptyChat(), { type: "context", agentId: "a1", context: ctx });
    s = applyChat(s, { type: "context", agentId: "a2", context: { ...ctx, used: 5 } });
    s = applyChat(s, { type: "context", agentId: "a1", context: null });
    expect(s.contexts).toEqual({ a1: null, a2: { ...ctx, used: 5 } });
    s = applyChat(s, { type: "commands", agentId: "a1", commands: [compact] });
    s = applyChat(s, { type: "commands", agentId: "a2", commands: [] });
    expect(s.commands).toEqual({ a1: [compact], a2: [] });
    // Un changement d'état ne les efface pas.
    s = applyChat(s, { type: "agentState", agentId: "a2", state: "thinking", detail: null });
    expect(s.contexts.a2?.used).toBe(5);
    expect(s.commands.a1).toEqual([compact]);
  });
});

describe("mentionsIn", () => {
  it("trouve @Nom sans tenir compte de la casse", () => {
    expect(mentionsIn("Salut @assistant !", agents)).toEqual([{ start: 6, end: 16, agentId: "a1" }]);
  });
  it("préfère le nom le plus long, avec espaces", () => {
    expect(mentionsIn("@le critique ?", agents)).toEqual([{ start: 0, end: 12, agentId: "a2" }]);
    expect(mentionsIn("@Le truc", agents)).toEqual([{ start: 0, end: 3, agentId: "a3" }]);
  });
  it("reconnaît @tous (agentId null)", () => {
    expect(mentionsIn("@Tous, debout", agents)).toEqual([{ start: 0, end: 5, agentId: null }]);
  });
  it("donne les mentions dans l'ordre du texte", () => {
    const m = mentionsIn("@Assistant et @tous", agents);
    expect(m.map((x) => x.agentId)).toEqual(["a1", null]);
  });
  it("exige une fin de mot et un début de mot", () => {
    expect(mentionsIn("@Assistants", agents)).toEqual([]);
    expect(mentionsIn("mail@Assistant", agents)).toEqual([]);
    expect(mentionsIn("@Assistant_x", agents)).toEqual([]);
    expect(mentionsIn("@Assistant9", agents)).toEqual([]);
    expect(mentionsIn("@Assistant.", agents)).toHaveLength(1);
    expect(mentionsIn("x9@Assistant", agents)).toEqual([]);
    expect(mentionsIn("é@Assistant", agents)).toEqual([]);
  });
  it("accepte un début de ligne et une mention en fin de texte", () => {
    expect(mentionsIn("a\n@Assistant", agents)).toEqual([{ start: 2, end: 12, agentId: "a1" }]);
  });
  it("ignore les @ inconnus, seuls ou vides", () => {
    expect(mentionsIn("@Inconnu @ @", agents)).toEqual([]);
    expect(mentionsIn("", agents)).toEqual([]);
  });
  it("le nom le plus long gagne même s'il est listé après", () => {
    const l = [{ id: "s", name: "Le" }, { id: "l", name: "Le Critique" }];
    expect(mentionsIn("@Le Critique", l)).toEqual([{ start: 0, end: 12, agentId: "l" }]);
  });
  it("une mention n'existe qu'à partir d'un @", () => {
    expect(mentionsIn("xtous", agents)).toEqual([]);
    expect(mentionsIn("Assistant", agents)).toEqual([]);
  });
  it("ignore un agent sans nom", () => {
    expect(mentionsIn("@ x", [{ id: "z", name: "" }])).toEqual([]);
  });
});

describe("recipients", () => {
  it("sans mention : l'agent par défaut (le premier)", () => {
    expect(recipients("Bonjour", agents).map((a) => a.id)).toEqual(["a1"]);
  });
  it("avec mentions : les mentionnés, sans doublon, dans l'ordre des agents", () => {
    expect(recipients("@Le Critique puis @assistant et @Assistant", agents).map((a) => a.id)).toEqual(["a1", "a2"]);
  });
  it("@tous : tous les agents", () => {
    expect(recipients("@tous", agents).map((a) => a.id)).toEqual(["a1", "a2", "a3"]);
  });
  it("@tous parmi d'autres mentions : tous les agents", () => {
    expect(recipients("@Assistant @tous", agents).map((a) => a.id)).toEqual(["a1", "a2", "a3"]);
  });
  it("sans agent : personne", () => {
    expect(recipients("Bonjour", [])).toEqual([]);
    expect(recipients("@tous", [])).toEqual([]);
  });
});

describe("completeMention", () => {
  it("propose les noms qui commencent par ce qui est tapé", () => {
    expect(completeMention("Dis @le", 7, agents)).toEqual({ start: 4, end: 7, names: ["Le Critique", "Le"] });
  });
  it("propose tout après un @ seul, @tous compris", () => {
    expect(completeMention("@", 1, agents)).toEqual({
      start: 0,
      end: 1,
      names: ["Assistant", "Le Critique", "Le", "tous"],
    });
  });
  it("tient compte du curseur, pas de la fin du texte", () => {
    expect(completeMention("@As suite", 3, agents)).toEqual({ start: 0, end: 3, names: ["Assistant"] });
  });
  it("accepte des espaces dans le nom en cours", () => {
    expect(completeMention("@Le C", 5, agents)).toEqual({ start: 0, end: 5, names: ["Le Critique"] });
  });
  it("pas de proposition sans @, collé à un mot, ou sans correspondance", () => {
    expect(completeMention("bonjour", 7, agents)).toBeNull();
    expect(completeMention("mail@As", 7, agents)).toBeNull();
    expect(completeMention("@Zorro", 6, agents)).toBeNull();
    expect(completeMention("@As\nsuite", 9, agents)).toBeNull();
    expect(completeMention("", 0, agents)).toBeNull();
  });
  it("cherche un @ plus ancien si le plus récent ne convient pas", () => {
    expect(completeMention("@Le x @Le", 9, agents)?.start).toBe(6);
    expect(completeMention("@Le C @zz", 9, agents)).toBeNull();
  });
  it("ne remonte pas au-delà de 40 caractères", () => {
    const long = [{ id: "L", name: "A" + "b".repeat(60) }];
    const text = "@A" + "b".repeat(60);
    expect(completeMention(text, 40, long)?.start).toBe(0);
    expect(completeMention(text, 41, long)).toBeNull();
  });
  it("ignore les agents sans nom", () => {
    expect(completeMention("@", 1, [{ id: "z", name: "" }])).toEqual({ start: 0, end: 1, names: ["tous"] });
  });
  it("pas de proposition quand le curseur précède le @", () => {
    expect(completeMention("x @As", 2, agents)).toBeNull();
  });
  it("sans agent : seulement @tous", () => {
    expect(completeMention("@t", 2, [])).toEqual({ start: 0, end: 2, names: ["tous"] });
  });
});

describe("insertMention", () => {
  it("remplace la saisie par le nom complet, suivi d'une espace", () => {
    const c = completeMention("Dis @as, plus", 7, agents)!;
    expect(insertMention("Dis @as, plus", c, "Assistant")).toEqual({
      text: "Dis @Assistant , plus",
      caret: 15,
    });
  });
  it("ne double pas une espace déjà présente", () => {
    const c = completeMention("Dis @as et plus", 7, agents)!;
    expect(insertMention("Dis @as et plus", c, "Assistant")).toEqual({
      text: "Dis @Assistant et plus",
      caret: 15,
    });
  });
  it("en fin de texte", () => {
    const c = completeMention("@", 1, agents)!;
    expect(insertMention("@", c, "tous")).toEqual({ text: "@tous ", caret: 6 });
  });
});

describe("agentStateLabel", () => {
  it("donne un libellé français par état", () => {
    expect(agentStateLabel("idle")).toBe("prêt");
    expect(agentStateLabel("starting")).toBe("démarrage");
    expect(agentStateLabel("thinking")).toBe("réfléchit");
    expect(agentStateLabel("waiting")).toBe("attend ton accord");
    expect(agentStateLabel("needsAuth")).toBe("connexion requise");
    expect(agentStateLabel("error")).toBe("erreur");
  });
});

describe("hasRejectOption", () => {
  const opt = (kind: PermissionOption["kind"]): PermissionOption => ({ optionId: kind, name: kind, kind });
  it("est faux sans option de refus", () => {
    expect(hasRejectOption([])).toBe(false);
    expect(hasRejectOption([opt("allow_once"), opt("allow_always")])).toBe(false);
  });
  it("est vrai dès qu'une option refuse déjà", () => {
    expect(hasRejectOption([opt("allow_once"), opt("reject_once")])).toBe(true);
    expect(hasRejectOption([opt("reject_always")])).toBe(true);
  });
});

const chan = (id: string, members: string[], name = id): Channel => ({ id, name, members, createdBy: "h-1", at: "2026-01-01T10:00:00Z" });

describe("un agent dans plusieurs fils", () => {
  it("la clé d'une instance donne son agent et son fil ; dans le principal, l'agent seul", () => {
    expect([cleInstance("a1"), cleInstance("a1", "fil"), cleInstance("a1", "c1")]).toEqual(["a1", "a1", "a1@c1"]);
    expect(["a1", "a1@c1"].map(agentDe)).toEqual(["a1", "a1"]);
    expect(["a1", "a1@c1"].map(filDe)).toEqual(["fil", "c1"]);
  });

  it("chaque fil a son état, son contexte, ses commandes, ses images et son secours", () => {
    const ctx = { used: 1, max: 10, compactAt: 80, estimated: false };
    const commande = { name: "compact", description: "", hint: null };
    let s = applyChat(emptyChat(), {
      type: "history",
      messages: [],
      agents: [
        { agentId: "a1", state: "idle", detail: null },
        { agentId: "a1", thread: "c1", state: "thinking", detail: "d", context: ctx, commands: [commande], images: true, fallback: "fort", pause: "human" },
      ],
      permissions: [],
    });
    expect(s.agents).toEqual({ a1: { state: "idle", detail: null }, "a1@c1": { state: "thinking", detail: "d" } });
    expect(s.contexts).toEqual({ a1: null, "a1@c1": ctx });
    expect(s.commands).toEqual({ a1: [], "a1@c1": [commande] });
    expect(s.images).toEqual({ a1: null, "a1@c1": true });
    expect(s.fallbacks).toEqual({ a1: null, "a1@c1": "fort" });
    // La pause est à l'agent, partout.
    expect(s.pauses).toEqual({ a1: "human" });

    const la = { agentId: "a1", thread: "c1" };
    s = applyChat(s, { type: "agentState", ...la, state: "idle", detail: null });
    s = applyChat(s, { type: "context", ...la, context: null });
    s = applyChat(s, { type: "commands", ...la, commands: [] });
    s = applyChat(s, { type: "agentImages", ...la, images: false });
    s = applyChat(s, { type: "agentFallback", ...la, model: null });
    expect(s.agents["a1@c1"].state).toBe("idle");
    expect([s.contexts["a1@c1"], s.commands["a1@c1"], s.images["a1@c1"], s.fallbacks["a1@c1"]]).toEqual([null, [], false, null]);
    expect(Object.keys(s.agents)).toEqual(["a1", "a1@c1"]);
  });
});

describe("fils dans le réducteur", () => {
  it("history charge les canaux et marque l'état comme chargé", () => {
    const s = applyChat(emptyChat(), { type: "history", messages: [], channels: [chan("c1", ["a1"])], agents: [], permissions: [] });
    expect(s.channels).toEqual([chan("c1", ["a1"])]);
    expect(s.loaded).toBe(true);
  });

  it("history sans canaux (ancien moteur) donne une liste vide", () => {
    const s = applyChat(emptyChat(), { type: "history", messages: [], agents: [], permissions: [] } as any);
    expect(s.channels).toEqual([]);
  });

  it("channel ajoute un canal puis le remplace par id", () => {
    let s = applyChat(emptyChat(), { type: "channel", channel: chan("c1", ["a1"], "Un") });
    s = applyChat(s, { type: "channel", channel: chan("c2", ["a2"], "Deux") });
    s = applyChat(s, { type: "channel", channel: chan("c1", ["a1"], "Renommé") });
    expect(s.channels.map((c) => c.name)).toEqual(["Renommé", "Deux"]);
  });
});

describe("channelMessages", () => {
  const ms = [msg("1"), msg("2", { channel: "c1" }), msg("3")];
  it("garde les messages du canal, dans l'ordre", () => {
    expect(channelMessages(ms, "fil").map((m) => m.id)).toEqual(["1", "3"]);
    expect(channelMessages(ms, "c1").map((m) => m.id)).toEqual(["2"]);
    expect(channelMessages(ms, "zz")).toEqual([]);
  });
});

describe("unreadCounts", () => {
  const fini = (id: string, over: Partial<ChatMessage> = {}) => msg(id, { status: "done", ...over });
  const ms = [fini("1"), fini("2", { channel: "c1" }), fini("3", { channel: "c1" }), fini("4", { channel: "c1" })];
  it("compte les messages après le dernier vu, par canal", () => {
    expect(unreadCounts(ms, { fil: 1, c1: 1 }, "h-1")).toEqual({ fil: 0, c1: 2 });
  });
  it("un canal jamais vu compte tout", () => {
    expect(unreadCounts(ms, {}, "h-1")).toEqual({ fil: 1, c1: 3 });
  });
  it("ne compte pas ses propres messages", () => {
    const own = [fini("1", { authorId: "h-1", authorKind: "human" }), fini("2")];
    expect(unreadCounts(own, {}, "h-1")).toEqual({ fil: 1 });
  });
  it("le message d'un autre humain compte", () => {
    expect(unreadCounts([fini("1", { authorId: "h-2", authorKind: "human" })], {}, "h-1")).toEqual({ fil: 1 });
  });
  it("un vu supérieur au total ne donne jamais de négatif", () => {
    expect(unreadCounts([fini("1")], { fil: 5 }, "h-1")).toEqual({ fil: 0 });
  });
  it("un message qui s'écrit ne compte qu'une fois fini, même commencé sous nos yeux", () => {
    const l = [fini("1"), fini("2", { status: "streaming" }), fini("3", { channel: "c1" }), fini("4")];
    const lus = { fil: dejaLus(l, "fil"), c1: dejaLus(l, "c1") };
    expect(lus).toEqual({ fil: 1, c1: 1 });
    expect(unreadCounts(l.slice(0, 2), lus, "h-1")).toEqual({ fil: 0 });
    expect(unreadCounts([l[0], { ...l[1], status: "error" }], lus, "h-1")).toEqual({ fil: 1 });
    expect(dejaLus([], "fil")).toBe(0);
    expect(dejaLus([fini("1", { status: "streaming" }), fini("2")], "fil")).toBe(0);
  });
  it("un message d'agent de même id que soi (autre genre) compte", () => {
    expect(unreadCounts([fini("1", { authorId: "h-1", authorKind: "agent" })], {}, "h-1")).toEqual({ fil: 1 });
  });
});

describe("noms et destinataires d'un fil", () => {
  it("nom par défaut : noms joints par « · »", () => {
    expect(defaultChannelName(["Critique", "Rédacteur"])).toBe("Critique · Rédacteur");
    expect(defaultChannelName(["Seul"])).toBe("Seul");
  });

  const agents = [
    { id: "a1", name: "Critique" },
    { id: "a2", name: "Rédacteur" },
    { id: "a3", name: "Autre" },
  ];
  it("tous les membres, dans l'ordre du canal ; non-membres ignorés", () => {
    expect(channelRecipients(chan("c", ["a2", "a1"]), agents).map((a) => a.id)).toEqual(["a2", "a1"]);
  });
  it("un membre inconnu du projet est ignoré", () => {
    expect(channelRecipients(chan("c", ["zz", "a3"]), agents).map((a) => a.id)).toEqual(["a3"]);
  });
});

describe("contextFromSelection", () => {
  const el = (over: any) => ({ canvas: "root", kind: "note", x: 0, y: 0, w: 1, h: 1, text: "", ...over });
  const project = {
    elements: {
      n1: el({ text: "Une note courte" }),
      n2: el({ text: "x".repeat(5000) }),
      n3: el({ text: "y".repeat(60) }),
      n4: el({ text: "" }),
      p1: el({ kind: "portal", text: "Étiquette", target: "c1" }),
      p2: el({ kind: "portal", text: "Perdu", target: "absent" }),
      s1: el({ canvas: "c1", text: "Premier" }),
      s2: el({ canvas: "c1", text: "Second" }),
      s3: el({ canvas: "c1", kind: "portal", text: "Portail interne", target: "c2" }),
      s4: el({ canvas: "c1", text: "" }),
    },
    canvases: { root: { name: "Principal", parent: null }, c1: { name: "Sous-sujet", parent: "root" }, c2: { name: "Autre", parent: "c1" } },
    documents: { d1: { title: "Plan", section: "s", order: 0, body: "Corps du plan" } },
  };
  const one = (id: string): ContextItem => contextFromSelection(project, [id])[0];

  it("cadre : son titre, puis le texte de ce qu'il contient, dans l'ordre de lecture", () => {
    const elements = {
      f: el({ kind: "cadre", text: "\n Tri \nsuite", w: 500, h: 500 }),
      b: el({ y: 100, cadre: "f", text: "Bas " }),
      a: el({ y: 10, cadre: "f", text: "Haut" }),
      v: el({ y: 50, cadre: "f" }),
      x: el({ text: "Dehors" }),
      g: el({ kind: "cadre", text: "z".repeat(5000) }),
      s: el({ kind: "cadre" }),
    };
    const l = contextFromSelection({ ...project, elements }, ["f", "s", "g"]);
    expect(l[0]).toEqual({ id: "f", kind: "note", title: "Tri", text: "Tri\nHaut\nBas" });
    expect(l[1]).toEqual({ id: "s", kind: "note", title: "Cadre sans titre", text: "Cadre sans titre" });
    expect(l[2].title).toHaveLength(40);
    elements.a.text = "y".repeat(5000);
    expect(contextFromSelection({ ...project, elements }, ["f"])[0].text).toHaveLength(4000);
  });

  it("note : titre = début du texte (40 car.), texte entier", () => {
    expect(one("n1")).toEqual({ id: "n1", kind: "note", title: "Une note courte", text: "Une note courte" });
    expect(one("n3").title).toBe("y".repeat(40));
    expect(one("n3").text).toBe("y".repeat(60));
  });
  it("note : texte tronqué à 4000 caractères", () => {
    expect(one("n2").text).toBe("x".repeat(4000));
  });
  it("note vide : titre de repli", () => {
    expect(one("n4").title).toBe("Note vide");
  });
  it("note : le titre ne garde que la première ligne", () => {
    const p = { ...project, elements: { a: el({ text: "Ligne un\nLigne deux" }) } };
    expect(contextFromSelection(p, ["a"])[0].title).toBe("Ligne un");
  });
  it("portail : kind canvas, titre = nom du canevas cible, texte = notes de la cible", () => {
    expect(one("p1")).toEqual({ id: "p1", kind: "canvas", title: "Sous-sujet", text: "Premier\nSecond\nPortail interne" });
  });
  it("portail sans cible : titre = étiquette, texte vide", () => {
    const p = { ...project, elements: { q: el({ kind: "portal", text: "Sans cible" }) } };
    expect(contextFromSelection(p, ["q"])[0]).toEqual({ id: "q", kind: "canvas", title: "Sans cible", text: "" });
  });
  it("portail : cible disparue, titre = étiquette et texte vide", () => {
    expect(one("p2")).toEqual({ id: "p2", kind: "canvas", title: "Perdu", text: "" });
  });
  it("portail : texte tronqué à 4000", () => {
    const p = { ...project, elements: { ...project.elements, big: el({ canvas: "c1", text: "z".repeat(5000) }) } };
    expect(contextFromSelection(p, ["p1"])[0].text.length).toBe(4000);
  });
  it("document", () => {
    expect(one("d1")).toEqual({ id: "d1", kind: "document", title: "Plan", text: "Corps du plan" });
  });
  it("document sans titre, corps tronqué", () => {
    const p = { ...project, documents: { d: { title: "", section: "s", order: 0, body: "b".repeat(5000) } } };
    const c = contextFromSelection(p, ["d"])[0];
    expect(c.title).toBe("Sans titre");
    expect(c.text.length).toBe(4000);
  });
  it("ids inconnus ignorés, ordre conservé", () => {
    expect(contextFromSelection(project, ["zz", "n1", "d1"]).map((c) => c.id)).toEqual(["n1", "d1"]);
  });
});

describe("contextPreview", () => {
  it("garde le début du texte, avec une ellipse si coupé", () => {
    expect(contextPreview("court")).toBe("court");
    expect(contextPreview("a".repeat(200))).toBe("a".repeat(200));
    expect(contextPreview("a".repeat(201))).toBe("a".repeat(200) + "…");
  });
});

describe("message inconnu", () => {
  it("laisse la conversation telle quelle", () => {
    // Un moteur plus récent, ou un message pour une autre partie de l'interface.
    const s = emptyChat();
    const code = { type: "code", fichiers: [], versions: false, git: true, propositions: false };
    expect(applyChat(s, code as unknown as Parameters<typeof applyChat>[1])).toBe(s);
  });
});
