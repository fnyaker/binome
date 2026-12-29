import { describe, expect, it } from "vitest";

import { type AgentState, type Channel, type ChatState, type Permission, emptyChat } from "./chat";
import { agentsDuFil, auTravail, etatDes, etatDuFil, nomInstance, nonLusEnTout, nouveauDe, occupesParmi, planPret, quoiDansLeFil, ranger } from "./fils";

const fil = (id: string, x: Partial<Channel> = {}): Channel => ({ id, name: id, members: ["a1"], createdBy: "h", at: "", ...x });
const chat = (etats: Record<string, AgentState>, permissions: string[] = []): ChatState => ({
  ...emptyChat(),
  agents: Object.fromEntries(Object.entries(etats).map(([k, state]) => [k, { state, detail: null }])),
  permissions: permissions.map((thread, i) => ({ requestId: `r${i}`, agentId: "a1", messageId: "m", title: "", options: [], ...(thread !== "fil" && { thread }) }) as Permission),
});
const agents = [
  { id: "a1", name: "Assistant" },
  { id: "a2", name: "Critique" },
];

describe("ranger", () => {
  it("met chaque fil sous celui d'où un agent l'a ouvert", () => {
    const r = ranger([
      fil("a"),
      fil("b", { parent: "fil", createdBy: "a2" }),
      fil("a1", { parent: "a", createdBy: "a2" }),
      fil("c"),
      fil("a11", { parent: "a1", createdBy: "a2" }),
      fil("a2", { parent: "a", createdBy: "a2" }),
    ]);
    expect(r.ouverts.map((o) => [o.fil.id, o.rang])).toEqual([["a", 0], ["a1", 1], ["a11", 2], ["a2", 1], ["b", 0], ["c", 0]]);
    expect([r.autres, r.fermes]).toEqual([[], []]);
  });

  it("range à part ceux des flux et les fermés, le dernier d'abord ; un fil dont le parent est fermé reste", () => {
    const r = ranger([
      fil("vieux", { closed: true }),
      fil("reste", { parent: "vieux", createdBy: "a1" }),
      fil("flux", { createdBy: "a1" }),
      fil("flux fini", { createdBy: "a1", closed: true }),
      fil("confié à un autre", { createdBy: "a2" }),
    ]);
    expect(r.ouverts.map((o) => [o.fil.id, o.rang])).toEqual([["reste", 0], ["confié à un autre", 0]]);
    expect(r.autres.map((c) => c.id)).toEqual(["flux"]);
    expect(r.fermes.map((c) => c.id)).toEqual(["flux fini", "vieux"]);
  });
});

describe("l'état d'un fil", () => {
  it("une demande d'accord passe avant tout, puis le travail, puis une panne", () => {
    const c = chat({ a1: "idle", "a1@t": "thinking", "a2@t": "error", "a1@w": "waiting", "a1@s": "starting", "a1@p": "error", "a1@n": "needsAuth" }, ["d", "t2"]);
    expect(["fil", "t", "w", "s", "p", "n", "d", "vide"].map((f) => etatDuFil(c, f))).toEqual([
      "repos", "travaille", "travaille", "travaille", "panne", "panne", "accord", "repos",
    ]);
    expect(etatDuFil(chat({ a1: "waiting" }, ["fil"]), "fil")).toBe("accord");
    expect(etatDes(c, ["vide", "p", "t"])).toBe("travaille");
    expect(etatDes(c, ["p", "d"])).toBe("accord");
    expect(etatDes(c, ["vide", "p"])).toBe("panne");
    expect(etatDes(c, [])).toBe("repos");
  });

  it("dit en une ligne ce qui s'y fait", () => {
    const c = chat({ "a1@t": "thinking", "a1@d": "thinking", "a2@d": "starting" });
    expect(quoiDansLeFil(agents, c, "fil")).toBeNull();
    expect(quoiDansLeFil(agents, c, "t")).toBe("Assistant : réfléchit");
    expect(quoiDansLeFil(agents, c, "d")).toBe("2 agents au travail");
  });

  it("nomme ceux qui travaillent, dans un fil ou dans tous, une fois chacun", () => {
    const c = chat({ a1: "thinking", "a1@t": "waiting", "a2@t": "starting", "a3@t": "error", a4: "idle" });
    expect(auTravail(c)).toEqual(["a1", "a2"]);
    expect(auTravail(c, "fil")).toEqual(["a1"]);
    expect(auTravail(c, "t")).toEqual(["a1", "a2"]);
  });
});

it("dit qui l'on peut corriger dans ce fil", () => {
  const c = chat({ a1: "thinking", "a2@t": "waiting" });
  expect(occupesParmi(agents, c, "fil").map((a) => a.id)).toEqual(["a1"]);
  expect(occupesParmi(agents, c, "t").map((a) => a.id)).toEqual(["a2"]);
  expect(occupesParmi([], c, "t")).toEqual([]);
});

it("un plan est prêt quand l'agent a fini d'y répondre", () => {
  const m = (authorKind: "human" | "agent" | "system", status: "done" | "streaming" | "cancelled" = "done") => ({ authorKind, status });
  expect(planPret([m("human"), m("agent")])).toBe(true);
  for (const dernier of [m("human"), m("system"), m("agent", "streaming"), m("agent", "cancelled")]) expect(planPret([m("agent"), dernier])).toBe(false);
  expect(planPret([])).toBe(false);
  expect(planPret([m("human"), m("agent"), m("human")])).toBe(false);
});

it("nomme un agent avec son fil, sauf dans le principal", () => {
  const noms = ["a1", "a1@c1", "a1@absent", "a9@c1"].map((cle) => nomInstance(agents, [fil("c1", { name: "Bras" })], cle));
  expect(noms).toEqual(["Assistant", "Assistant · Bras", "Assistant", "L'agent · Bras"]);
});

it("tous les agents dans le fil principal, ses membres dans un autre", () => {
  expect(agentsDuFil(agents, undefined)).toEqual(agents);
  expect(agentsDuFil(agents, fil("c", { members: ["a2"] })).map((a) => a.id)).toEqual(["a2"]);
});

it("ne compte en tout que les fils de l'humain et le principal", () => {
  const channels = [fil("moi"), fil("agent", { parent: "fil", createdBy: "a2" }), fil("flux", { createdBy: "a1" }), fil("fermé", { closed: true })];
  expect(nonLusEnTout(channels, { fil: 1, moi: 2, agent: 4, flux: 8, "fermé": 16 })).toBe(3);
  expect(nonLusEnTout([], {})).toBe(0);
});

it("reconnaît le fil que l'humain vient d'ouvrir", () => {
  const channels = [fil("ancien"), fil("d'un autre", { createdBy: "h2" }), fil("neuf")];
  expect(nouveauDe(channels, new Set(["ancien"]), "h")?.id).toBe("neuf");
  expect(nouveauDe(channels, new Set(["ancien", "neuf"]), "h")).toBeUndefined();
});
