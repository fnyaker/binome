// Notifications du système quand un agent attend l'humain ou a fini, et que la
// page n'est pas regardée (voir docs/telephone.md). Éteintes par défaut : la
// permission du navigateur n'est demandée que quand l'humain les allume, sur
// cet appareil. Leur texte ne cite ni message, ni commande.

import type { AgentState, ChatState } from "./chat";

const CLE = "binome.notifications";

/** Le navigateur sait-il notifier ? */
export const notificationsPossibles = (): boolean => typeof globalThis.Notification === "function";

/** Allumées par l'humain et toujours permises par le navigateur. */
export function notificationsActives(): boolean {
  return notificationsPossibles() && localStorage.getItem(CLE) === "1" && Notification.permission === "granted";
}

/** Demande la permission du navigateur ; les notifications ne s'allument que
 * s'il l'accorde. */
export async function activerNotifications(): Promise<NotificationPermission> {
  if (!notificationsPossibles()) return "denied";
  const reponse = await Notification.requestPermission();
  if (reponse === "granted") localStorage.setItem(CLE, "1");
  return reponse;
}

export function desactiverNotifications() {
  localStorage.removeItem(CLE);
}

export interface Avis {
  /** Deux avis de même étiquette : le second remplace le premier. */
  etiquette: string;
  texte: string;
}

const AU_TRAVAIL: (AgentState | undefined)[] = ["starting", "thinking", "waiting"];
const FINS: Partial<Record<AgentState, string>> = {
  idle: "a fini",
  error: "s'est arrêté sur une erreur",
  needsAuth: "a besoin que tu te connectes à son compte",
};

/** Ce qui mérite de prévenir l'humain entre deux états du fil : une demande
 * d'autorisation, un agent qui s'arrête. `agents` : ceux que l'humain connaît
 * (un sous-agent qui finit ne le regarde pas). */
export function avisDe(
  avant: Pick<ChatState, "agents" | "permissions">,
  apres: Pick<ChatState, "agents" | "permissions">,
  agents: { id: string; name: string; spawnedBy?: string | null }[],
): Avis[] {
  const demandes = apres.permissions
    .filter((p) => !avant.permissions.some((a) => a.requestId === p.requestId))
    .map((p) => ({
      etiquette: p.requestId,
      texte: `${agents.find((a) => a.id === p.agentId)?.name ?? "Un agent"} attend ton autorisation.`,
    }));
  const fins = agents.flatMap((a) => {
    const fin = FINS[apres.agents[a.id]?.state];
    if (a.spawnedBy || !fin || !AU_TRAVAIL.includes(avant.agents[a.id]?.state)) return [];
    return [{ etiquette: a.id, texte: `${a.name} ${fin}.` }];
  });
  return [...demandes, ...fins];
}

/** Montre ces avis, si l'humain les a allumés et ne regarde pas la page. */
export async function prevenir(avis: Avis[], projet: string, regardee: boolean): Promise<void> {
  if (avis.length === 0 || regardee || !notificationsActives()) return;
  // Sur téléphone, seul le service worker peut notifier ; il rouvre la page.
  const sw = await navigator.serviceWorker?.getRegistration();
  for (const a of avis) {
    const options = { body: a.texte, tag: a.etiquette, data: location.pathname + location.search };
    if (sw) await sw.showNotification(projet, options);
    else new Notification(projet, options).onclick = () => window.focus();
  }
}
