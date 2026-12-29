import { describe, expect, it } from "vitest";

import {
  APPROVAL_KINDS,
  DEFAULT_SHORTCUT,
  REGLAGES_CHANGES,
  formatShortcut,
  limitChoice,
  limitFrom,
  matchesShortcut,
  parseShortcut,
  permissionLabel,
  shortcutFromEvent,
  stopSummary,
} from "./securite";

const key = (k: string, mods: Partial<{ ctrlKey: boolean; altKey: boolean; shiftKey: boolean; metaKey: boolean }> = {}) => ({
  key: k,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  metaKey: false,
  ...mods,
});

describe("raccourci de l'arrêt d'urgence", () => {
  it("se lit et s'écrit, modificateurs dans un ordre fixe", () => {
    expect(DEFAULT_SHORTCUT).toBe("Ctrl+Shift+Backspace");
    expect(parseShortcut("Ctrl+Shift+Backspace")).toEqual({ ctrl: true, alt: false, shift: true, meta: false, key: "Backspace" });
    expect(parseShortcut(" shift + ctrl + backspace ")).toEqual(parseShortcut("Ctrl+Shift+Backspace"));
    expect(parseShortcut("Alt+Meta+p")).toEqual({ ctrl: false, alt: true, shift: false, meta: true, key: "P" });
    expect(formatShortcut(parseShortcut("meta+alt+shift+ctrl+x")!)).toBe("Ctrl+Alt+Shift+Meta+X");
    expect(formatShortcut(parseShortcut("Ctrl+Escape")!)).toBe("Ctrl+Escape");
  });

  it("refuse un raccourci sans Ctrl, Alt ni Meta, ou sans touche", () => {
    expect(parseShortcut("Shift+Backspace")).toBeNull();
    expect(parseShortcut("Backspace")).toBeNull();
    expect(parseShortcut("Ctrl+Shift")).toBeNull();
    expect(parseShortcut("Ctrl+")).toBeNull();
    expect(parseShortcut("Ctrl+A+B")).toBeNull();
    expect(parseShortcut("Ctrl++A")).toBeNull();
    expect(parseShortcut("")).toBeNull();
  });

  it("reconnaît la touche pressée", () => {
    const s = DEFAULT_SHORTCUT;
    expect(matchesShortcut(key("Backspace", { ctrlKey: true, shiftKey: true }), s)).toBe(true);
    expect(matchesShortcut(key("Backspace", { ctrlKey: true }), s)).toBe(false);
    expect(matchesShortcut(key("Backspace", { ctrlKey: true, shiftKey: true, altKey: true }), s)).toBe(false);
    expect(matchesShortcut(key("Backspace", { ctrlKey: true, shiftKey: true, metaKey: true }), s)).toBe(false);
    expect(matchesShortcut(key("Delete", { ctrlKey: true, shiftKey: true }), s)).toBe(false);
    expect(matchesShortcut(key("p", { altKey: true, metaKey: true }), "Alt+Meta+P")).toBe(true);
    expect(matchesShortcut(key("p", { altKey: true, metaKey: true, ctrlKey: true }), "Alt+Meta+P")).toBe(false);
    expect(matchesShortcut(key("Backspace", { ctrlKey: true, shiftKey: true }), "n'importe quoi")).toBe(false);
  });

  it("s'enregistre en pressant les touches", () => {
    expect(shortcutFromEvent(key("k", { ctrlKey: true, altKey: true }))).toBe("Ctrl+Alt+K");
    expect(shortcutFromEvent(key("Backspace", { ctrlKey: true, shiftKey: true }))).toBe("Ctrl+Shift+Backspace");
    expect(shortcutFromEvent(key("Escape", { metaKey: true }))).toBe("Meta+Escape");
    // Une touche de modification seule, ou sans Ctrl, Alt ni Meta : rien.
    expect(shortcutFromEvent(key("Control", { ctrlKey: true }))).toBeNull();
    expect(shortcutFromEvent(key("Shift", { ctrlKey: true, shiftKey: true }))).toBeNull();
    expect(shortcutFromEvent(key("Alt", { altKey: true }))).toBeNull();
    expect(shortcutFromEvent(key("Meta", { metaKey: true }))).toBeNull();
    expect(shortcutFromEvent(key("a", { shiftKey: true }))).toBeNull();
  });

  it("nomme la barre d'espace « Space »", () => {
    expect(shortcutFromEvent(key(" ", { ctrlKey: true }))).toBe("Ctrl+Space");
    expect(matchesShortcut(key(" ", { ctrlKey: true }), "Ctrl+Space")).toBe(true);
    expect(matchesShortcut(key(" ", { ctrlKey: true }), "Ctrl+space")).toBe(true);
    expect(matchesShortcut(key("s", { ctrlKey: true }), "Ctrl+Space")).toBe(false);
    expect(parseShortcut("Alt+space")).toEqual({ ctrl: false, alt: true, shift: false, meta: false, key: "Space" });
  });
});

describe("approbations et limites", () => {
  it("annonce les réglages enregistrés par un événement nommé", () => {
    expect(REGLAGES_CHANGES).toBe("binome:reglages");
  });

  it("nomme chaque catégorie", () => {
    expect(APPROVAL_KINDS.map((k) => k.kind)).toEqual(["permission", "delete", "commit", "push", "pull", "network", "flow", "card", "merge", "backend", "image"]);
    expect(APPROVAL_KINDS.find((k) => k.kind === "pull")!.label).toBe("Récupération Git");
    expect(permissionLabel("permission")).toBe("Autorisation du harness");
    expect(permissionLabel("delete")).toBe("Suppression");
    expect(permissionLabel("commit")).toBe("Commit Git");
    expect(permissionLabel("push")).toBe("Push Git");
    expect(permissionLabel("commit")).toBe("Commit Git");
    expect(permissionLabel("network")).toBe("Accès réseau nouveau");
    expect(permissionLabel("flow")).toBe("Flux créé par un agent");
    expect(permissionLabel("card")).toBe("Écriture d'une carte");
    expect(permissionLabel("merge")).toBe("Travail d'un agent à reprendre");
    expect(permissionLabel("image")).toBe("Image demandée à un service");
    expect(permissionLabel("projectOptions")).toBe("Option ajoutée au projet");
    expect(permissionLabel("projectMethod")).toBe("Méthode du projet");
    expect(permissionLabel("sharedMethod")).toBe("Méthode de tous les projets");
    // D'un moteur plus récent : la demande s'affiche quand même.
    expect(permissionLabel("inconnue")).toBe("Demande d'un agent");
    expect(permissionLabel(undefined)).toBe("Autorisation du harness");
  });

  it("découpe une limite pour son champ et la reconstruit", () => {
    expect(limitChoice("auto")).toBe("auto");
    expect(limitChoice("none")).toBe("none");
    expect(limitChoice(3)).toBe("value");
    expect(limitFrom("auto", 2, 4)).toBe("auto");
    expect(limitFrom("none", 2, 4)).toBe("none");
    expect(limitFrom("value", 6, 4)).toBe(6);
    expect(limitFrom("value", 2.7, 1)).toBe(2);
    // Saisie vide ou trop petite : le minimum.
    expect(limitFrom("value", Number.NaN, 4)).toBe(4);
    expect(limitFrom("value", 1, 64)).toBe(64);
  });

  it("résume un arrêt d'urgence", () => {
    expect(stopSummary({ agents: 0, containers: 0 })).toBe("Rien ne tournait.");
    expect(stopSummary({ agents: 1, containers: 0 })).toBe("Arrêté : 1 agent, 0 conteneur.");
    expect(stopSummary({ agents: 2, containers: 3 })).toBe("Arrêté : 2 agents, 3 conteneurs.");
    expect(stopSummary({ agents: 0, containers: 1 })).toBe("Arrêté : 0 agent, 1 conteneur.");
  });
});
