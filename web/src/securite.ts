// Sécurité : raccourci de l'arrêt d'urgence, approbations, limites des
// conteneurs (voir docs/securite.md).

import type { ApprovalKind, Limit, StopReport } from "./api";
import { tr, trn } from "./langues/langue";

/** Miroir de `binome_store::settings::DEFAULT_EMERGENCY_SHORTCUT` : aucun
 * navigateur ne s'en sert. */
export const DEFAULT_SHORTCUT = "Ctrl+Shift+Backspace";

export interface Shortcut {
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  meta: boolean;
  key: string;
}

const MODIFIERS = ["ctrl", "alt", "shift", "meta"] as const;
const NAMES: Record<(typeof MODIFIERS)[number], string> = { ctrl: "Ctrl", alt: "Alt", shift: "Shift", meta: "Meta" };

/** Une touche, telle qu'on l'écrit : une lettre en capitale, sinon son nom
 * (`Backspace`, `Escape`…) avec une capitale ; la barre d'espace est `Space`. */
export const keyName = (key: string): string =>
  key === " " ? "Space" : key.charAt(0).toUpperCase() + key.slice(1);

/** Lit `Ctrl+Shift+Backspace`. Il faut Ctrl, Alt ou Meta (Shift seul se tape
 * en écrivant) et une seule touche. */
export function parseShortcut(text: string): Shortcut | null {
  const s: Shortcut = { ctrl: false, alt: false, shift: false, meta: false, key: "" };
  for (const part of text.split("+").map((p) => p.trim())) {
    const mod = MODIFIERS.find((m) => m === part.toLowerCase());
    if (mod) s[mod] = true;
    else if (s.key !== "" || part === "") return null;
    else s.key = keyName(part);
  }
  return s.key !== "" && (s.ctrl || s.alt || s.meta) ? s : null;
}

export function formatShortcut(s: Shortcut): string {
  return [...MODIFIERS.filter((m) => s[m]).map((m) => NAMES[m]), s.key].join("+");
}

interface KeyLike {
  key: string;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
}

/** Le raccourci d'une touche pressée, ou `null` (touche de modification
 * seule, ou ni Ctrl, ni Alt, ni Meta). */
export function shortcutFromEvent(e: KeyLike): string | null {
  if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return null;
  const s: Shortcut = { ctrl: e.ctrlKey, alt: e.altKey, shift: e.shiftKey, meta: e.metaKey, key: keyName(e.key) };
  return s.ctrl || s.alt || s.meta ? formatShortcut(s) : null;
}

/** La touche pressée est-elle le raccourci `text` ? */
export function matchesShortcut(e: KeyLike, text: string): boolean {
  const s = parseShortcut(text);
  return (
    s !== null &&
    s.ctrl === e.ctrlKey &&
    s.alt === e.altKey &&
    s.shift === e.shiftKey &&
    s.meta === e.metaKey &&
    s.key === keyName(e.key)
  );
}

export const APPROVAL_KINDS: { kind: ApprovalKind; label: string }[] = [
  { kind: "permission", label: tr("Autorisation du harness") },
  { kind: "delete", label: tr("Suppression") },
  { kind: "commit", label: tr("Commit Git") },
  { kind: "push", label: tr("Push Git") },
  { kind: "pull", label: tr("Récupération Git") },
  { kind: "network", label: tr("Accès réseau nouveau") },
  { kind: "flow", label: tr("Flux créé par un agent") },
  { kind: "card", label: tr("Écriture d'une carte") },
  { kind: "merge", label: tr("Travail d'un agent à reprendre") },
  { kind: "backend", label: tr("Droits du back-end d'une carte") },
  { kind: "image", label: tr("Image demandée à un service") },
];

/** Celles-ci ont leurs propres modes (heritage.ts), et ne sont pas dans la liste. */
const AUTRES_DEMANDES: Record<string, string> = {
  projectOptions: tr("Option ajoutée au projet"),
  projectMethod: tr("Méthode du projet"),
  sharedMethod: tr("Méthode de tous les projets"),
};

/** Le titre de la carte d'une demande (anciennes demandes : celle du harness). */
export function permissionLabel(kind = "permission"): string {
  return AUTRES_DEMANDES[kind] ?? APPROVAL_KINDS.find((k) => k.kind === kind)?.label ?? tr("Demande d'un agent");
}

/** Le choix d'un champ de limite. */
export function limitChoice(l: Limit): "auto" | "none" | "value" {
  return typeof l === "number" ? "value" : l;
}

/** La limite d'un champ : un entier, au moins `min`. */
export function limitFrom(choice: "auto" | "none" | "value", value: number, min: number): Limit {
  if (choice !== "value") return choice;
  return Number.isFinite(value) ? Math.max(min, Math.floor(value)) : min;
}


/** Ce qu'a fait un arrêt d'urgence, en une phrase. */
export function stopSummary(r: StopReport): string {
  if (r.agents === 0 && r.containers === 0) return tr("Rien ne tournait.");
  return tr("Arrêté : {agents}, {conteneurs}.", {
    agents: trn(r.agents, "{n} agent", "{n} agents"),
    conteneurs: trn(r.containers, "{n} conteneur", "{n} conteneurs"),
  });
}

/** Événement de la fenêtre : les réglages viennent d'être enregistrés
 * (`detail` : les réglages). */
export const REGLAGES_CHANGES = "binome:reglages";
