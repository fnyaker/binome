// Notification système quand une approbation attend l'humain (voir
// docs/securite.md). Éteinte par défaut : la permission du navigateur n'est
// demandée que quand l'humain l'allume, et il peut l'éteindre.

import type { Permission } from "./chat";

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

/** Les demandes de `apres` absentes de `avant`. */
export function nouvellesDemandes(avant: Permission[], apres: Permission[]): Permission[] {
  return apres.filter((p) => !avant.some((a) => a.requestId === p.requestId));
}

/** Prévient de chaque demande, si les notifications sont allumées et que la
 * page n'est pas sous les yeux de l'humain ; rend le nombre envoyé. */
export function notifierDemandes(demandes: Permission[], projet: string, visible: boolean): number {
  if (visible || !notificationsActives()) return 0;
  for (const p of demandes)
    new Notification("Binome : une approbation attend", { body: `${projet} — ${p.title}`, tag: p.requestId });
  return demandes.length;
}
