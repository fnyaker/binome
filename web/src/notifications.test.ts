import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Permission } from "./chat";
import {
  activerNotifications,
  desactiverNotifications,
  notificationsActives,
  notificationsPossibles,
  notifierAvis,
  notifierDemandes,
  nouvellesDemandes,
} from "./notifications";

const demande = (requestId: string, title = "Accès réseau refusé : exemple.fr"): Permission => ({
  requestId,
  agentId: "a1",
  messageId: "m1",
  title,
  options: [],
  kind: "network",
});

class FausseNotification {
  static permission: NotificationPermission = "default";
  static requestPermission = vi.fn(async () => FausseNotification.permission);
  static envoyees: { title: string; options?: NotificationOptions }[] = [];
  constructor(title: string, options?: NotificationOptions) {
    FausseNotification.envoyees.push({ title, options });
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
    expect(notifierDemandes([demande("r1")], "Projet", false)).toBe(0);
  });

  it("repère les demandes nouvelles", () => {
    expect(nouvellesDemandes([demande("r1")], [demande("r1"), demande("r2")]).map((p) => p.requestId)).toEqual(["r2"]);
    expect(nouvellesDemandes([demande("r1")], [])).toEqual([]);
    expect(nouvellesDemandes([demande("r1"), demande("r2")], [demande("r2")])).toEqual([]);
  });

  it("préviennent d'une demande seulement si la page n'est pas sous les yeux", async () => {
    FausseNotification.permission = "granted";
    expect(notifierDemandes([demande("r1")], "Projet", false)).toBe(0);
    await activerNotifications();
    expect(notifierDemandes([demande("r1")], "Projet", true)).toBe(0);
    expect(notifierDemandes([demande("r1"), demande("r2", "Supprimer x")], "Projet", false)).toBe(2);
    expect(FausseNotification.envoyees).toEqual([
      { title: "Binome : une approbation attend", options: { body: "Projet — Accès réseau refusé : exemple.fr", tag: "r1" } },
      { title: "Binome : une approbation attend", options: { body: "Projet — Supprimer x", tag: "r2" } },
    ]);
  });

  it("préviennent aussi d'un avis attendu, une fois par question", async () => {
    FausseNotification.permission = "granted";
    await activerNotifications();
    const avis = { recette: "montrer", question: "Le titre va ?", nom: "Assistant", carte: "c", canevas: "racine" };
    expect(notifierAvis([], [avis], "Projet", true)).toBe(0);
    expect(notifierAvis([avis], [avis], "Projet", false)).toBe(0);
    expect(notifierAvis([{ ...avis, question: "" }], [avis], "Projet", false)).toBe(1);
    expect(notifierAvis([avis], [{ ...avis, recette: "site" }], "Projet", false)).toBe(1);
    expect(notifierAvis([{ ...avis, recette: "site" }, avis], [avis], "Projet", false)).toBe(0);
    expect(FausseNotification.envoyees).toEqual([
      { title: "Binome : Assistant attend ton avis", options: { body: "Projet — Le titre va ?", tag: "avis-montrer" } },
      { title: "Binome : Assistant attend ton avis", options: { body: "Projet — Le titre va ?", tag: "avis-site" } },
    ]);
  });
});
