import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { AgentState, Permission } from "./chat";
import {
  activerNotifications,
  desactiverNotifications,
  notificationsActives,
  notificationsPossibles,
  avisDe,
  prevenir,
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
    await prevenir([AVIS], "Projet", false);
  });

  it("ne partent que si l'humain ne regarde pas la page", async () => {
    FausseNotification.permission = "granted";
    await prevenir([AVIS], "Projet", false);
    await activerNotifications();
    await prevenir([AVIS], "Projet", true);
    await prevenir([], "Projet", false);
    expect(FausseNotification.envoyees).toEqual([]);
    await prevenir([AVIS, { etiquette: "a2", texte: "Critique a fini." }], "Projet", false);
    expect(FausseNotification.envoyees).toEqual([
      { title: "Projet", options: { body: "Assistant a fini.", tag: "a1", data: "/" } },
      { title: "Projet", options: { body: "Critique a fini.", tag: "a2", data: "/" } },
    ]);
    const focus = vi.spyOn(window, "focus").mockImplementation(() => {});
    FausseNotification.derniere.onclick!();
    expect(focus).toHaveBeenCalledOnce();
  });

  it("passent par le service worker quand il est là (téléphone)", async () => {
    const showNotification = vi.fn(async () => {});
    vi.stubGlobal("navigator", { serviceWorker: { getRegistration: async () => ({ showNotification }) } });
    FausseNotification.permission = "granted";
    await activerNotifications();
    await prevenir([AVIS], "Projet", false);
    expect(showNotification).toHaveBeenCalledExactlyOnceWith("Projet", { body: "Assistant a fini.", tag: "a1", data: "/" });
    expect(FausseNotification.envoyees).toEqual([]);
  });
});

describe("ce qui mérite de prévenir", () => {
  const AGENTS = [{ id: "a1", name: "Assistant" }, { id: "a2", name: "Critique", spawnedBy: null }, { id: "s1", name: "Aide", spawnedBy: "a1" }];
  const permission = (requestId: string, agentId = "a1") => ({ requestId, agentId, title: "rm -rf /secret" }) as Permission;
  const etat = (agents: Record<string, AgentState>, permissions: Permission[] = []) => ({
    agents: Object.fromEntries(Object.entries(agents).map(([id, state]) => [id, { state, detail: null }])),
    permissions,
  });

  it("une demande nouvelle, sans citer la commande", () => {
    const deux = etat({}, [permission("r1"), permission("r2"), permission("r3", "parti")]);
    expect(avisDe(etat({}, [permission("r1")]), deux, AGENTS)).toEqual([
      { etiquette: "r2", texte: "Assistant attend ton autorisation." },
      { etiquette: "r3", texte: "Un agent attend ton autorisation." },
    ]);
    expect(avisDe(deux, etat({}, [permission("r2")]), AGENTS)).toEqual([]);
  });

  it("un agent qui s'arrête, pas un sous-agent, ni à l'ouverture du projet", () => {
    for (const s of ["starting", "thinking", "waiting"] as const)
      expect(avisDe(etat({ a1: s, s1: s }), etat({ a1: "idle", s1: "idle" }), AGENTS)).toEqual([
        { etiquette: "a1", texte: "Assistant a fini." },
      ]);
    const fin = (s: AgentState) => avisDe(etat({ a2: "thinking" }), etat({ a2: s }), AGENTS).map((a) => a.texte);
    expect(fin("error")).toEqual(["Critique s'est arrêté sur une erreur."]);
    expect(fin("needsAuth")).toEqual(["Critique a besoin que tu te connectes à son compte."]);
    expect(fin("waiting")).toEqual([]);
    expect(avisDe(etat({}), etat({ a1: "idle" }), AGENTS)).toEqual([]);
    expect(avisDe(etat({ a1: "idle" }), etat({ a1: "idle" }), AGENTS)).toEqual([]);
    expect(avisDe(etat({ a1: "error" }), etat({ a1: "idle" }), AGENTS)).toEqual([]);
  });
});
