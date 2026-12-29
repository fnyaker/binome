import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { ProjectAgent } from "./api";
import { type AgentState, type ChatMessage, type Permission, emptyChat } from "./chat";
import {
  activerNotifications,
  desactiverNotifications,
  notificationsActives,
  notificationsPossibles,
  type Avis,
  CALME,
  attentesFlux,
  avisNouveaux,
  creerGuet,
  nouveaux,
  prevenir,
  sonnerieAllumee,
} from "./notifications";

const AVIS = { etiquette: "a1", texte: "Assistant a fini." };

class FausseNotification {
  static permission: NotificationPermission = "default";
  static requestPermission = vi.fn(async () => FausseNotification.permission);
  static derniere: FausseNotification;
  static envoyees: { title: string; options?: NotificationOptions }[] = [];
  onclick?: () => void;
  constructor(title: string, options?: NotificationOptions) {
    FausseNotification.envoyees.push({ title, options });
    FausseNotification.derniere = this;
  }
}

beforeEach(() => {
  localStorage.clear();
  FausseNotification.permission = "default";
  FausseNotification.envoyees = [];
  FausseNotification.requestPermission.mockClear();
  vi.stubGlobal("Notification", FausseNotification);
});
afterEach(() => vi.unstubAllGlobals());

describe("notifications système", () => {
  it("sont éteintes par défaut et ne demandent rien avant qu'on les allume", () => {
    expect(notificationsPossibles()).toBe(true);
    expect(notificationsActives()).toBe(false);
    expect(FausseNotification.requestPermission).not.toHaveBeenCalled();
  });

  it("s'allument si le navigateur l'accepte, s'éteignent à la demande", async () => {
    FausseNotification.permission = "granted";
    expect(await activerNotifications()).toBe("granted");
    expect(FausseNotification.requestPermission).toHaveBeenCalledOnce();
    expect(notificationsActives()).toBe(true);
    expect(localStorage.getItem("binome.notifications")).toBe("1");
    desactiverNotifications();
    expect(notificationsActives()).toBe(false);
  });

  it("se taisent ici quand le moteur prévient lui-même cet appareil", async () => {
    FausseNotification.permission = "granted";
    localStorage.setItem("binome.sonnerie", "1");
    expect(sonnerieAllumee(), "éteintes, elles le sont toutes").toBe(false);
    await activerNotifications();
    expect(sonnerieAllumee()).toBe(true);
    await prevenir(AVIS, "Projet", false);
    expect(FausseNotification.envoyees).toEqual([]);
    localStorage.removeItem("binome.sonnerie");
    expect(sonnerieAllumee()).toBe(false);
    await prevenir(AVIS, "Projet", false);
    expect(FausseNotification.envoyees).toHaveLength(1);
  });

  it("restent éteintes si l'humain ferme la demande sans répondre", async () => {
    FausseNotification.permission = "default";
    expect(await activerNotifications()).toBe("default");
    // Accordée plus tard dans le navigateur : il faut quand même les rallumer.
    FausseNotification.permission = "granted";
    expect(notificationsActives()).toBe(false);
  });

  it("restent éteintes si le navigateur refuse ou si la permission est retirée", async () => {
    FausseNotification.permission = "denied";
    expect(await activerNotifications()).toBe("denied");
    expect(notificationsActives()).toBe(false);
    FausseNotification.permission = "granted";
    await activerNotifications();
    FausseNotification.permission = "denied";
    expect(notificationsActives()).toBe(false);
  });

  it("n'existent pas sans l'API du navigateur", async () => {
    vi.stubGlobal("Notification", undefined);
    expect(notificationsPossibles()).toBe(false);
    expect(notificationsActives()).toBe(false);
    expect(await activerNotifications()).toBe("denied");
    await prevenir(AVIS, "Projet", false);
  });

  it("ne partent que si l'humain ne regarde pas la page", async () => {
    FausseNotification.permission = "granted";
    await prevenir(AVIS, "Projet", false);
    await activerNotifications();
    await prevenir(AVIS, "Projet", true);
    expect(FausseNotification.envoyees).toEqual([]);
    await prevenir(AVIS, "Projet", false);
    expect(FausseNotification.envoyees).toEqual([
      { title: "Projet", options: { body: "Assistant a fini.", tag: "a1", data: "/" } },
    ]);
    const focus = vi.spyOn(window, "focus").mockImplementation(() => {});
    FausseNotification.derniere.onclick!();
    expect(focus).toHaveBeenCalledOnce();
  });

  it("rouvrent la page demandée", async () => {
    FausseNotification.permission = "granted";
    await activerNotifications();
    await prevenir(AVIS, "Projet", false, "/?projet=p2");
    expect(FausseNotification.envoyees.at(-1)!.options!.data).toBe("/?projet=p2");
  });

  it("passent par le service worker quand il est là (téléphone)", async () => {
    const showNotification = vi.fn(async () => {});
    vi.stubGlobal("navigator", { serviceWorker: { getRegistration: async () => ({ showNotification }) } });
    FausseNotification.permission = "granted";
    await activerNotifications();
    await prevenir(AVIS, "Projet", false);
    expect(showNotification).toHaveBeenCalledExactlyOnceWith("Projet", { body: "Assistant a fini.", tag: "a1", data: "/" });
    expect(FausseNotification.envoyees).toEqual([]);
  });
});

describe("ce qui mérite de prévenir", () => {
  const AGENTS = [
    { id: "a1", name: "Assistant" },
    { id: "a2", name: "Critique", spawnedBy: null },
    { id: "a3", name: "Testeur" },
    { id: "s1", name: "Aide", spawnedBy: "flux:9" },
  ] as unknown as ProjectAgent[];
  const permission = (requestId: string, agentId = "a1") => ({ requestId, agentId, title: "rm -rf /secret" }) as Permission;
  let avis: Avis[];
  let guet: ReturnType<typeof creerGuet>;
  const voir = (etats: Record<string, AgentState>, permissions: Permission[] = [], dernier = "m1") =>
    guet.voir(
      {
        ...emptyChat(),
        agents: Object.fromEntries(Object.entries(etats).map(([id, state]) => [id, { state, detail: null }])),
        messages: [{ id: dernier }] as ChatMessage[],
        permissions,
      },
      AGENTS,
    );
  const textes = () => avis.map((a) => a.texte);
  beforeEach(() => {
    vi.useFakeTimers();
    avis = [];
    guet = creerGuet((a) => avis.push(a));
  });
  afterEach(() => void vi.useRealTimers());

  it("une demande nouvelle, une fois, sans citer la commande", () => {
    voir({ a1: "waiting" }, [permission("r1")]);
    expect(avis).toHaveLength(1);
    voir({ a1: "waiting" }, [permission("r1"), permission("r2", "parti")]);
    voir({ a1: "waiting" }, [permission("r2", "parti")]);
    vi.runAllTimers();
    expect(avis).toEqual([
      { etiquette: "r1", texte: "Assistant attend ton autorisation." },
      { etiquette: "r2", texte: "Un agent attend ton autorisation." },
    ]);
  });

  it("le travail fini, après un moment de calme", () => {
    for (const s of ["starting", "thinking", "waiting"] as const) {
      avis = [];
      voir({ a1: s }, [], s);
      voir({ a1: "idle" }, [], s);
      vi.advanceTimersByTime(CALME - 1);
      expect(avis).toEqual([]);
      vi.advanceTimersByTime(1);
      expect(avis).toEqual([{ etiquette: `fin:${s}`, texte: "Assistant a fini." }]);
    }
    // Les morceaux et les états suivants ne redisent rien.
    voir({ a1: "idle" });
    voir({ a1: "error" });
    vi.runAllTimers();
    expect(avis).toHaveLength(1);
  });

  it("des agents qui se passent la main : un seul avis, à la fin", () => {
    voir({ a1: "thinking" });
    voir({ a1: "idle" });
    vi.advanceTimersByTime(CALME / 2);
    voir({ a1: "idle", a2: "thinking" });
    vi.advanceTimersByTime(CALME * 2);
    // La réponse revient à celui qui a demandé.
    voir({ a1: "thinking", a2: "idle", a3: "thinking" });
    voir({ a1: "thinking", a2: "idle", a3: "idle" });
    vi.advanceTimersByTime(CALME * 2);
    expect(avis).toEqual([]);
    voir({ a1: "idle", a2: "idle", a3: "idle" });
    vi.runAllTimers();
    expect(textes()).toEqual(["Critique, Testeur et Assistant ont fini."]);
  });

  it("un agent de passage retient l'avis, mais n'est pas nommé", () => {
    voir({ a1: "thinking", s1: "thinking" });
    voir({ a1: "idle", s1: "thinking" });
    vi.advanceTimersByTime(CALME * 2);
    expect(avis).toEqual([]);
    voir({ a1: "idle", s1: "idle" });
    vi.runAllTimers();
    expect(textes()).toEqual(["Assistant a fini."]);
  });

  it("une panne tout de suite, sans dire en plus qu'il a fini", () => {
    voir({ a1: "thinking", a2: "starting" });
    voir({ a1: "error", a2: "starting" });
    expect(avis).toEqual([{ etiquette: "a1", texte: "Assistant s'est arrêté sur une erreur." }]);
    voir({ a1: "error", a2: "needsAuth" });
    voir({ a1: "idle", a2: "idle" });
    vi.runAllTimers();
    expect(textes()).toEqual(["Assistant s'est arrêté sur une erreur.", "Critique a besoin que tu te connectes à son compte."]);
  });

  it("un travail fini dans un fil vide", () => {
    const fil = (state: AgentState) => ({ ...emptyChat(), agents: { a1: { state, detail: null } } });
    guet.voir(fil("thinking"), AGENTS);
    guet.voir(fil("idle"), AGENTS);
    vi.runAllTimers();
    expect(textes()).toEqual(["Assistant a fini."]);
  });

  it("rien à l'ouverture d'un projet au repos, ni une fois la page fermée", () => {
    voir({});
    voir({ a1: "idle", a2: "error" });
    vi.runAllTimers();
    voir({ a1: "thinking" });
    voir({ a1: "idle" });
    guet.arreter();
    vi.runAllTimers();
    expect(avis).toEqual([]);
  });

  it("un avis attendu, une fois par question, sans la citer", () => {
    const attendu = { recette: "montrer", question: "Le titre va ?", nom: "Assistant", carte: "c", canevas: "racine" };
    const dit = [{ etiquette: "avis:montrer", texte: "Assistant attend ton avis." }];
    expect(avisNouveaux([], [attendu])).toEqual(dit);
    expect(avisNouveaux([attendu], [attendu])).toEqual([]);
    expect(avisNouveaux([{ ...attendu, question: "" }], [attendu])).toEqual(dit);
    expect(avisNouveaux([{ ...attendu, recette: "site" }], [attendu])).toEqual(dit);
    expect(avisNouveaux([{ ...attendu, recette: "site" }, attendu], [attendu])).toEqual([]);
  });

  it("ce que les flux attendent, une fois chacun", () => {
    const demande = { etape: "n", titre: "Accord", genre: "validation" as const, texte: "secret", champs: null, debut: "2026-01-01T00:00:00Z" };
    const recit = { id: "e", flux: "f", nom: "Relire", etat: "en-cours" as const, debut: "", origine: { genre: "main" }, etapes: {}, demandes: [demande] };
    const fiche = { id: "g", nom: "Point", description: "", noeuds: [], liens: [], actif: true, auteur: "a", auteurNom: "Zoé", aValider: true };
    const dit = attentesFlux([recit], [fiche, { ...fiche, id: "h", aValider: false }]);
    expect(dit).toEqual([
      { etiquette: "flux:e:n:2026-01-01T00:00:00Z", texte: "Le flux « Relire » attend ta réponse." },
      { etiquette: "flux:g", texte: "Le flux « Point » attend ta relecture." },
    ]);
    expect(nouveaux([], dit)).toEqual(dit);
    expect(nouveaux([dit[0]], dit)).toEqual([dit[1]]);
    expect(nouveaux(dit, [dit[0]])).toEqual([]);
  });
});
