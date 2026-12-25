// Notification système quand une approbation ou un avis attend l'humain (voir
// docs/securite.md). Éteinte par défaut : la permission du navigateur n'est
// demandée que quand l'humain l'allume, et il peut l'éteindre.

import type { AvisAttendu } from "./apercu";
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
  return prevenir(
    demandes.map((p) => ({ titre: "une approbation attend", corps: `${projet} — ${p.title}`, tag: p.requestId })),
    visible,
  );
}

/** De même pour les avis de `apres` qui n'étaient pas déjà demandés `avant`. */
export function notifierAvis(avant: AvisAttendu[], apres: AvisAttendu[], projet: string, visible: boolean): number {
  const nouveaux = apres.filter((a) => !avant.some((b) => b.recette === a.recette && b.question === a.question));
  return prevenir(
    nouveaux.map((a) => ({ titre: `${a.nom} attend ton avis`, corps: `${projet} — ${a.question}`, tag: `avis-${a.recette}` })),
    visible,
  );
}

function prevenir(annonces: { titre: string; corps: string; tag: string }[], visible: boolean): number {
  if (visible || !notificationsActives()) return 0;
  for (const a of annonces) new Notification(`Binome : ${a.titre}`, { body: a.corps, tag: a.tag });
  return annonces.length;
}
