// Prévenir cet appareil, Binome fermé (docs/sonner.md) : le navigateur s'abonne
// auprès de son service (Google, Apple, Mozilla, Microsoft) et donne l'adresse
// au moteur, qui y envoie des notifications chiffrées ; public/sw.js les montre.

import { type EtatSonnerie, api } from "./api";
import { activerNotifications, desactiverNotifications, sonnerieAllumee } from "./notifications";
import { tr } from "./langues/langue";

const CLE = "binome.sonnerie";

/** Ce navigateur sait-il recevoir une notification, Binome fermé ? */
export const sonneriePossible = (): boolean =>
  // pas-un-texte : le nom d'une API du navigateur
  isSecureContext && "serviceWorker" in navigator && "PushManager" in globalThis && "Notification" in globalThis;

const octets = (base64url: string): Uint8Array<ArrayBuffer> =>
  Uint8Array.from(atob(base64url.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));

const memeCle = (a: ArrayBuffer | null | undefined, b: Uint8Array): boolean =>
  !!a && a.byteLength === b.length && new Uint8Array(a).every((o, i) => o === b[i]);

async function gestionnaire(): Promise<PushManager> {
  const sw = await navigator.serviceWorker.getRegistration();
  if (!sw) throw new Error(tr("Le navigateur n'a pas installé Binome en arrière-plan : recharge la page, puis réessaie."));
  // Installé à l'instant : l'abonnement veut un service worker actif.
  return (await navigator.serviceWorker.ready).pushManager;
}

/** L'abonnement de ce navigateur, fait avec la clé `cle` ; un autre ne vaut rien. */
async function abonner(cle: string): Promise<PushSubscription> {
  const g = await gestionnaire();
  const voulue = octets(cle);
  const present = await g.getSubscription();
  if (present && memeCle(present.options.applicationServerKey, voulue)) return present;
  await present?.unsubscribe();
  return g.subscribe({ userVisibleOnly: true, applicationServerKey: voulue });
}

async function donner(cle: string): Promise<string> {
  const a = await abonner(cle);
  const { p256dh, auth } = a.toJSON().keys!;
  await api.sonnerie.abonner({ adresse: a.endpoint, p256dh, auth });
  return a.endpoint;
}

/** Allume : la permission du navigateur d'abord (Safari la veut dans le geste),
 * puis l'abonnement. Rend faux si l'humain ou le navigateur refuse. */
export async function allumerSonnerie(): Promise<boolean> {
  if ((await activerNotifications()) !== "granted") return false;
  const { cle } = await api.sonnerie.etat();
  await donner(cle);
  localStorage.setItem(CLE, "1");
  return true;
}

/** Éteint ici tout de suite, même si le moteur ou le service ne répond pas. */
export async function eteindreSonnerie(): Promise<void> {
  localStorage.removeItem(CLE);
  const a = await gestionnaire().then(
    (g) => g.getSubscription(),
    () => undefined,
  );
  if (!a) return;
  // Désabonné, le service refuse la suite, et le moteur l'oublie de lui-même.
  await Promise.allSettled([a.unsubscribe(), api.sonnerie.desabonner(a.endpoint)]);
}

/** Éteint toutes les notifications de cet appareil. */
export async function toutEteindre(): Promise<void> {
  desactiverNotifications();
  await eteindreSonnerie();
}

/** Remet d'accord le navigateur et le moteur, s'ils ne le sont plus : un
 * abonnement perdu ou remplacé, un appareil associé de nouveau. Rend ce que le
 * service a répondu de travers au dernier envoi. */
export async function entretenirSonnerie(): Promise<string | null> {
  if (!sonnerieAllumee() || !sonneriePossible()) return null;
  const etat: EtatSonnerie = await api.sonnerie.etat();
  const a = await abonner(etat.cle);
  const connu = etat.abonnements.find((x) => x.adresse === a.endpoint);
  if (!connu) await donner(etat.cle);
  return connu?.erreur ?? null;
}

/** Une notification tout de suite, pour voir. */
export async function essayerSonnerie(): Promise<void> {
  const { cle } = await api.sonnerie.etat();
  await api.sonnerie.essayer(await donner(cle));
}

/** Tant que la page est regardée, l'appareil ne sonne pas ; dès qu'elle ne
 * l'est plus, le moteur le sait. Rend de quoi arrêter. */
export function suivreRegard(): () => void {
  const partir = () => {
    if (sonnerieAllumee() && document.visibilityState === "hidden") api.sonnerie.partir();
  };
  document.addEventListener("visibilitychange", partir);
  return () => document.removeEventListener("visibilitychange", partir);
}

