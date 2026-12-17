import { describe, expect, it } from "vitest";

import {
  ChatMessage,
  ChatState,
  Permission,
  PermissionOption,
  agentStateLabel,
  applyChat,
  completeMention,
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
  it("part d'un état vide", () => {
    expect(emptyChat()).toEqual({ messages: [], agents: {}, permissions: [] });
  });

  it("history remplace tout", () => {
    const before: ChatState = {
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

  it("agentState remplace l'état d'un agent", () => {
    let s = applyChat(emptyChat(), { type: "agentState", agentId: "a1", state: "starting", detail: null });
    s = applyChat(s, { type: "agentState", agentId: "a2", state: "error", detail: "boum" });
    s = applyChat(s, { type: "agentState", agentId: "a1", state: "idle", detail: null });
    expect(s.agents).toEqual({
      a1: { state: "idle", detail: null },
      a2: { state: "error", detail: "boum" },
    });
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
