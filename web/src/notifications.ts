// Notifications du système quand les agents attendent l'humain ou ont fini, et que la
// page n'est pas regardée (voir docs/telephone.md). Éteintes par défaut : la
// permission du navigateur n'est demandée que quand l'humain les allume, sur
// cet appareil. Leur texte ne cite ni message, ni commande.

import { enCeMoment } from "./activite";
import type { AvisAttendu } from "./apercu";
import type { ProjectAgent } from "./api";
import type { AgentState, ChatState } from "./chat";
import type { Fiche } from "./flux/modele";
import { type Recit, questions } from "./flux/recits";
import { tr } from "./langues/langue";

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

/** Le moteur prévient cet appareil lui-même, Binome ouvert ou fermé (sonnerie.ts). */
export const sonnerieAllumee = (): boolean => localStorage.getItem("binome.sonnerie") === "1" && notificationsActives();

export function desactiverNotifications() {
  localStorage.removeItem(CLE);
}

export interface Avis {
  /** Deux avis de même étiquette : le second remplace le premier. */
  etiquette: string;
  texte: string;
}

/** Le temps, en ms, avant de dire que le travail est fini : un agent qui
 * passe la main à un autre, ou reprend un message en attente, n'a pas fini. */
export const CALME = 2000;

const AU_TRAVAIL: AgentState[] = ["starting", "thinking", "waiting"];
const PANNES: Partial<Record<AgentState, string>> = {
  error: tr("s'est arrêté sur une erreur"),
  needsAuth: tr("a besoin que tu te connectes à son compte"),
};

type Fil = Pick<ChatState, "agents" | "messages" | "channels" | "permissions">;

/** Suit le travail des agents (activite.ts) et ne prévient qu'une fois de
 * chaque chose : une demande d'autorisation, une panne, et la fin du travail
 * quand plus aucun agent n'est occupé. */
export function creerGuet(prevenir: (a: Avis) => void) {
  let demandes = new Set<string>();
  let etats = new Map<string, AgentState>();
  // Ceux qui ont fini depuis le dernier avis, dans l'ordre : id et nom.
  const finis = new Map<string, string>();
  let attente: ReturnType<typeof setTimeout> | undefined;
  return {
    voir(fil: Fil, agents: ProjectAgent[]) {
      for (const p of fil.permissions)
        if (!demandes.has(p.requestId))
          prevenir({
            etiquette: p.requestId,
            texte: tr("{nom} attend ton autorisation.", { nom: agents.find((a) => a.id === p.agentId)?.name ?? tr("Un agent") }),
          });
      demandes = new Set(fil.permissions.map((p) => p.requestId));

      const lignes = enCeMoment(agents, fil);
      const travaille = (e: AgentState | undefined) => AU_TRAVAIL.includes(e!);
      // Un agent de passage rend compte à son flux ou à son tournoi, pas à l'humain.
      for (const { id, nom, etat } of lignes.filter((l) => !agents.find((a) => a.id === l.id)!.spawnedBy)) {
        if (travaille(etat)) finis.delete(id);
        else if (travaille(etats.get(id))) {
          if (PANNES[etat]) prevenir({ etiquette: id, texte: `${nom} ${PANNES[etat]}.` });
          else finis.set(id, nom);
        }
      }
      etats = new Map(lignes.map((l) => [l.id, l.etat]));

      clearTimeout(attente);
      if (finis.size === 0 || lignes.some((l) => travaille(l.etat))) return;
      attente = setTimeout(() => {
        const noms = [...finis.values()];
        finis.clear();
        const dernier = noms.pop();
        const texte = noms.length > 0 ? tr("{noms} et {dernier} ont fini.", { noms: noms.join(", "), dernier }) : tr("{dernier} a fini.", { dernier });
        // Le même message pour deux onglets du projet, un autre au tour suivant.
        prevenir({ etiquette: `fin:${fil.messages.at(-1)?.id}`, texte });
      }, CALME);
    },
    arreter: () => clearTimeout(attente),
  };
}

/** Ceux de `apres` qui n'étaient pas déjà demandés `avant` : un agent attend
 * que l'humain juge l'aperçu. */
export function avisNouveaux(avant: AvisAttendu[], apres: AvisAttendu[]): Avis[] {
  return apres
    .filter((a) => !avant.some((b) => b.recette === a.recette && b.question === a.question))
    .map((a) => ({ etiquette: `avis:${a.recette}`, texte: tr("{nom} attend ton avis.", { nom: a.nom }) }));
}

/** Ce que les flux attendent de l'humain : une réponse, ou une relecture. */
export const attentesFlux = (recits: Recit[], fiches: Fiche[]): Avis[] => [
  ...questions(recits).map((q) => ({ etiquette: `flux:${q.execution}:${q.etape}:${q.debut}`, texte: tr("Le flux « {nom} » attend ta réponse.", { nom: q.nom }) })),
  ...fiches.filter((f) => f.aValider).map((f) => ({ etiquette: `flux:${f.id}`, texte: tr("Le flux « {nom} » attend ta relecture.", { nom: f.nom }) })),
];

/** Les avis de `apres` qui n'étaient pas dans `avant`. */
export const nouveaux = (avant: Avis[], apres: Avis[]): Avis[] => apres.filter((a) => !avant.some((b) => b.etiquette === a.etiquette));

/** Montre cet avis, si l'humain les a allumés et ne regarde pas la page.
 * `adresse` : la page à rouvrir. Si le moteur prévient déjà cet appareil, rien
 * ici : la même chose sonnerait deux fois. */
export async function prevenir(a: Avis, projet: string, regardee: boolean, adresse = location.pathname + location.search): Promise<void> {
  if (regardee || !notificationsActives() || sonnerieAllumee()) return;
  // Sur téléphone, seul le service worker peut notifier ; il rouvre la page.
  const sw = await navigator.serviceWorker?.getRegistration();
  const options = { body: a.texte, tag: a.etiquette, data: adresse };
  if (sw) await sw.showNotification(projet, options);
  else new Notification(projet, options).onclick = () => window.focus();
}
