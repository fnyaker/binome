import { describe, expect, it } from "vitest";

import {
  type Outil,
  duree,
  enCeMoment,
  phrasePause,
  etapeDuPlan,
  etapes,
  muet,
  etatOutil,
  faitMaintenant,
  finDePensee,
  outilsDe,
  planDe,
  suiteDuMessage,
  sorteDeLigne,
  texteDe,
} from "./activite";
import { type Activity, type ChatMessage, type PlanStatus, emptyChat } from "./chat";

const outil = (id: string, at?: number, status: Outil["status"] = "completed"): Outil => ({
  kind: "tool",
  id,
  title: `Outil ${id}`,
  status,
  at,
});
const plan = (...status: PlanStatus[]): Activity => ({
  kind: "plan",
  id: "plan",
  entries: status.map((s, i) => ({ content: `E${i + 1}`, status: s })),
});
const msg = (x: Partial<ChatMessage>): ChatMessage => ({
  id: "m",
  channel: "fil",
  authorId: "a1",
  authorName: "Assistant",
  authorKind: "agent",
  text: "",
  thought: "",
  at: "2026-01-01T00:00:00Z",
  status: "streaming",
  activities: [],
  context: [],
  ...x,
});

describe("pause et modèle de secours", () => {
  const agents = [{ id: "a1", name: "Assistant" }, { id: "a2", name: "Critique" }] as Parameters<typeof enCeMoment>[0];
  it("dit qui est en pause, tout de suite ou à la fin de son tour", () => {
    const chat = {
      ...emptyChat(),
      agents: { a2: { state: "thinking" as const, detail: null } },
      pauses: { a1: "human" as const, a2: "human" as const },
      fallbacks: { a2: "fort (Codex)" },
      messages: [msg({ authorId: "a2" })],
    };
    const [a, b] = enCeMoment(agents, chat);
    expect(a).toMatchObject({ quoi: "en pause", pause: true, secours: null, actif: false });
    expect(b).toMatchObject({ quoi: "Réfléchit", pause: true, secours: "fort (Codex)", actif: true });
  });
  it("dit pourquoi : un budget atteint, le mode économie", () => {
    const [a, b] = enCeMoment(agents, { ...emptyChat(), pauses: { a1: "budget", a2: "economy" } });
    expect([a.quoi, b.quoi]).toEqual(["budget atteint", "en mode économie"]);
    expect(phrasePause("human", true)).toBe("En pause à la fin de ce tour.");
    expect(phrasePause("budget", true)).toBe("Budget atteint : il s'arrête à la fin de ce tour.");
    expect(phrasePause("economy", true)).toBe(phrasePause("economy", false));
    expect(phrasePause("human", false)).toBe("En pause : tes messages l'attendent.");
    expect(phrasePause("budget", false)).toBe("Budget atteint : tes messages l'attendent. Reprendre remet le compteur à zéro.");
    expect(phrasePause("economy", false)).toBe("Mode économie : il te répond, mais les autres agents attendent.");
  });
  it("une erreur se lit même en pause ; sans pause, rien n'est dit", () => {
    const chat = { ...emptyChat(), agents: { a1: { state: "error" as const, detail: "boum" } }, pauses: { a1: "human" as const, a2: null } };
    const [a, b] = enCeMoment(agents, chat);
    expect(a.quoi).toBe("boum");
    expect(b).toMatchObject({ quoi: "prêt", pause: false, secours: null });
    const part = { ...emptyChat(), agents: { a1: { state: "starting" as const, detail: null } }, pauses: { a1: "human" as const } };
    expect(enCeMoment(agents, part)[0].quoi).not.toBe("en pause");
  });
});

describe("étapes d'un message", () => {
  it("remet le texte et les outils dans l'ordre où ils sont venus", () => {
    const e = etapes({ text: "Avant.\n\nMilieu.\n\nFin.", activities: [outil("c", 17), outil("a", 6), plan("pending"), outil("b", 8)] });
    expect(e).toEqual([
      { t: "texte", texte: "Avant." },
      // Rien que des blancs entre a et b : un seul groupe.
      { t: "outils", outils: [outil("a", 6), outil("b", 8)] },
      { t: "texte", texte: "Milieu." },
      { t: "outils", outils: [outil("c", 17)] },
      { t: "texte", texte: "Fin." },
    ]);
  });

  it("met au début un outil sans position (anciens messages)", () => {
    const e = etapes({ text: "Texte", activities: [outil("z", 5), outil("a")] });
    expect(e.map((x) => x.t)).toEqual(["outils", "texte", "outils"]);
    expect(etapes({ text: "", activities: [] })).toEqual([]);
    expect(etapes({ text: "Texte", activities: [outil("a"), outil("b", 0)] })).toHaveLength(2);
  });

  it("donne le texte ou les outils d'une étape", () => {
    expect(texteDe({ t: "texte", texte: "x" })).toBe("x");
    expect(texteDe({ t: "outils", outils: [] })).toBe(false);
    expect(outilsDe({ t: "outils", outils: [outil("a")] })).toEqual([outil("a")]);
    expect(outilsDe({ t: "texte", texte: "x" })).toBe(false);
  });
});

describe("plan", () => {
  it("dit l'étape en cours", () => {
    expect(planDe({ activities: [outil("a"), plan("pending")] })).toEqual([{ content: "E1", status: "pending" }]);
    expect(etapeDuPlan({ activities: [plan("completed", "in_progress", "pending")] })).toBe("Étape 2 sur 3 : E2");
    expect(etapeDuPlan({ activities: [plan("in_progress")] })).toBe("Étape 1 sur 1 : E1");
    expect(etapeDuPlan({ activities: [plan("completed")] })).toBeNull();
    expect(etapeDuPlan({ activities: [] })).toBeNull();
  });
});

describe("ce que fait l'agent", () => {
  it("nomme l'outil en cours, sinon dit s'il écrit ou réfléchit", () => {
    expect(faitMaintenant({ text: "", activities: [] })).toBe("Réfléchit");
    expect(faitMaintenant({ text: "Bon", activities: [] })).toBe("Écrit");
    expect(faitMaintenant({ text: "Bon", activities: [outil("a", 3)] })).toBe("Réfléchit");
    expect(faitMaintenant({ text: "Bon", activities: [outil("a", 3, "in_progress"), outil("b", 3)] })).toBe("Outil a");
    expect(faitMaintenant({ text: "Bon", activities: [outil("a", 3, "in_progress"), outil("b", 3, "pending")] })).toBe("Outil b");
    expect(faitMaintenant({ text: "", activities: [outil("a", 0, "failed"), plan("pending")] })).toBe("Réfléchit");
  });

  it("montre la fin de la réflexion, à partir d'un mot entier", () => {
    expect(finDePensee(" court \n")).toBe("court");
    expect(finDePensee("x".repeat(240))).toBe("x".repeat(240));
    expect(finDePensee("début coupé " + "y".repeat(236))).toBe("…" + "y".repeat(236));
  });

  it("écrit une durée", () => {
    expect([-5, 0, 59_999, 60_000, 185_000, 3_599_000, 3_600_000, 3_725_000].map(duree)).toEqual([
      "0 s",
      "0 s",
      "59 s",
      "1 min 00 s",
      "3 min 05 s",
      "59 min 59 s",
      "1 h 00 min",
      "1 h 02 min",
    ]);
  });

  it("dit l'état d'un outil seulement s'il apprend quelque chose", () => {
    expect(etatOutil(outil("a"), false)).toBeNull();
    expect(etatOutil(outil("a", 0, "failed"), true)).toBe("échec");
    expect(etatOutil(outil("a", 0, "in_progress"), false)).toBe("en cours");
    expect(etatOutil(outil("a", 0, "pending"), true)).toBe("arrêté");
  });

  it("colore les lignes d'un changement de fichier seulement", () => {
    expect(["+ a", "- a", "a", "+a", "-a"].map((l) => sorteDeLigne({ category: "edit" }, l))).toEqual(["ajout", "retrait", null, null, null]);
    expect(sorteDeLigne({ category: "execute" }, "- a")).toBeNull();
  });
});

describe("en ce moment", () => {
  const agents = [
    { id: "a1", name: "Assistant" },
    { id: "a2", name: "Critique" },
  ];
  const humain = (text: string, channel = "fil") => msg({ id: text, authorId: "h", authorKind: "human", status: "done", text, channel });

  it("montre les agents au repos sans plus", () => {
    const vieux = msg({ status: "streaming" });
    expect(enCeMoment(agents, { ...emptyChat(), messages: [vieux], agents: { a1: { state: "idle", detail: null } } })).toEqual(
      agents.map((a) => ({ id: a.id, nom: a.name, etat: "idle", actif: false, quoi: "prêt", plan: null, depuis: null, canal: null, ailleurs: [], attente: 0, pause: false, secours: null })),
    );
  });

  it("dit ce que fait un agent, depuis quand, où, et ce qui l'attend", () => {
    const canal = { id: "c1", name: "Atelier", members: ["a2"], createdBy: "h", at: "" };
    const [a1, a2] = enCeMoment(agents, {
      agents: { a1: { state: "thinking", detail: null }, "a2@c1": { state: "thinking", detail: null } },
      channels: [canal],
      messages: [
        msg({ id: "vieux", status: "done", at: "hier" }),
        // Écrit juste avant le tour : il l'a déjà lu.
        humain("avant"),
        msg({ activities: [outil("a", 0, "in_progress"), plan("in_progress")] }),
        msg({ id: "m2", authorId: "a2", channel: "c1", at: "midi" }),
        humain("sans mention"),
        humain("@Critique toi"),
        humain("@tous"),
        humain("en privé", "c1"),
        msg({ id: "x", authorId: "a2", status: "done", text: "@Assistant" }),
      ],
    });
    expect(a1).toEqual({
      id: "a1",
      nom: "Assistant",
      etat: "thinking",
      actif: true,
      quoi: "Outil a",
      plan: "Étape 1 sur 1 : E1",
      depuis: "2026-01-01T00:00:00Z",
      canal: { id: "fil", nom: "fil" },
      ailleurs: [],
      attente: 2,
      pause: false,
      secours: null,
    });
    expect(a2).toMatchObject({ quoi: "Réfléchit", canal: { id: "c1", nom: "Atelier" }, depuis: "midi", attente: 1, plan: null });
  });

  it("sépare les fils d'un même agent : dans l'un, ou là où c'est le plus pressé", () => {
    const chat = {
      ...emptyChat(),
      channels: ["c1", "c2", "c3", "c4", "c5"].map((id) => ({ id, name: id.toUpperCase(), members: ["a1"], createdBy: "h", at: "" })),
      agents: {
        a1: { state: "thinking" as const, detail: null },
        "a1@c5": { state: "error" as const, detail: null },
        "a1@c4": { state: "needsAuth" as const, detail: null },
        "a1@c3": { state: "starting" as const, detail: null },
        "a1@c1": { state: "waiting" as const, detail: null },
        "a1@c2": { state: "idle" as const, detail: null },
        "a2@c1": { state: "thinking" as const, detail: null },
      },
      fallbacks: { "a1@c1": "fort" },
      messages: [
        msg({ activities: [outil("a", 0, "in_progress")] }),
        // Écrit dans le principal, d'un autre fil.
        msg({ id: "d", thread: "c3", at: "tôt" }),
        msg({ id: "m1", channel: "c1", at: "midi" }),
        humain("ici", "c1"),
      ],
    };
    const [partout] = enCeMoment(agents, chat);
    expect(partout).toMatchObject({ etat: "waiting", canal: { id: "c1", nom: "C1" }, secours: "fort", attente: 1 });
    expect(partout.ailleurs.map((f) => f.id)).toEqual(["fil", "c3", "c4", "c5"]);
    expect(enCeMoment(agents, chat, "fil")[0]).toMatchObject({ quoi: "Outil a", canal: { id: "fil" }, secours: null, attente: 0 });
    expect(enCeMoment(agents, chat, "c3")[0]).toMatchObject({ etat: "starting", depuis: "tôt" });
    const repos = enCeMoment(agents, chat, "c2")[0];
    expect(repos).toMatchObject({ actif: false, canal: null });
    expect(repos.ailleurs[0]).toEqual({ id: "c1", nom: "C1" });
  });

  it("à deux dans un fil, chacun a son tour ; un message déjà fini n'est pas le tour en cours", () => {
    const [a1, a2] = enCeMoment(agents, {
      ...emptyChat(),
      agents: { a1: { state: "thinking", detail: null }, a2: { state: "thinking", detail: null } },
      messages: [
        msg({ at: "tôt" }),
        msg({ id: "m2", authorId: "a2", at: "midi" }),
        msg({ id: "dit", at: "tard", status: "done" }),
      ],
    });
    expect([a1.depuis, a2.depuis]).toEqual(["tôt", "midi"]);
  });

  it("dit ce que devient un message : l'agent s'y met, ou le lira", () => {
    const suite = (messages: ChatMessage[], state: "idle" | "thinking" = "thinking") =>
      suiteDuMessage(enCeMoment(agents, { ...emptyChat(), messages, agents: { a1: { state, detail: null } } })[0]);
    expect(suite([humain("@Assistant à changer"), msg({ activities: [outil("a", 0, "in_progress")] })])).toBe("Assistant : Outil a");
    expect(suite([msg({}), humain("@Assistant à changer")])).toBe("Assistant le lira à la fin de ce tour.");
    expect(suite([humain("@Assistant à changer")], "idle")).toBeNull();
    expect(suiteDuMessage(undefined)).toBeNull();
  });

  it("montre le détail d'un démarrage ou d'une panne, et une attente d'accord", () => {
    const quoi = (state: "starting" | "error" | "waiting" | "thinking", detail: string | null, messages: ChatMessage[] = []) =>
      enCeMoment(agents, { ...emptyChat(), messages, agents: { a1: { state, detail } } })[0].quoi;
    expect(quoi("starting", "Préparation du conteneur")).toBe("Préparation du conteneur");
    expect(quoi("starting", null)).toBe("démarrage");
    expect(quoi("error", "panne")).toBe("panne");
    expect(quoi("waiting", null, [msg({ text: "x" })])).toBe("attend ton accord");
    expect(quoi("thinking", null)).toBe("réfléchit");
    expect(quoi("thinking", "Compactage", [msg({ text: "x" })])).toBe("Compactage");
  });
});

it("repère une bulle qui serait vide", () => {
  const m = { text: " \n", status: "done", authorKind: "agent", images: [] } as Parameters<typeof muet>[0];
  expect(muet(m)).toBe(true);
  expect(muet({ ...m, images: undefined })).toBe(true);
  expect(muet({ ...m, text: "oui" })).toBe(false);
  expect(muet({ ...m, status: "cancelled" })).toBe(false);
  expect(muet({ ...m, authorKind: "human" })).toBe(false);
  expect(muet({ ...m, images: [{}] } as typeof m)).toBe(false);
});
