// L'accès depuis un autre appareil (docs/acces-distant.md) : côté appareil,
// l'association ; chez le propriétaire, ce que montre la rubrique des réglages.

import { type AccesDistant, type AppareilAssocie, type EtatAcces, garderJeton, setLocalName } from "./api";
import { tr } from "./langues/langue";

/** Le code du QR (`#associer=…`), retiré de l'adresse. */
export function lireCode(): string | null {
  const m = location.hash.match(/^#associer=([A-Za-z0-9]+)$/);
  if (!m) return null;
  // Stryker disable next-line StringLiteral: le titre est ignoré par les navigateurs.
  history.replaceState(null, "", location.pathname + location.search);
  return m[1];
}

/** Dix caractères se recopient mieux en deux fois. */
export const grouper = (code: string) => `${code.slice(0, 5)} ${code.slice(5)}`;

/** Un autre appareil ne joint le PC qu'en HTTPS ; le PC, jamais. */
const auLoin = (loc: Pick<Location, "protocol">) => loc.protocol === "https:";

export const doitAssocier = (loc: Pick<Location, "protocol">, code: string | null, jeton: string) =>
  auLoin(loc) && (code !== null || jeton === "");

/** L'appareil a été retiré : il faut l'associer de nouveau. */
export const jetonRefuse = (loc: Pick<Location, "protocol">, e: unknown) =>
  auLoin(loc) && e instanceof Error && e.message.startsWith("401 ");

/** Un nom à proposer, d'après le navigateur. */
export function nomAppareil(ua: string): string {
  const noms: [RegExp, string][] = [
    [/iPhone/, "iPhone"],
    [/iPad/, "iPad"],
    [/Android.*Mobile/, tr("Téléphone Android")],
    [/Android/, tr("Tablette Android")],
    [/Macintosh/, tr("Mac")],
    [/Windows/, tr("PC Windows")],
    [/Linux/, tr("PC Linux")],
  ];
  return noms.find(([motif]) => motif.test(ua))?.[1] ?? tr("Appareil");
}

/** Échange le code contre le jeton de l'appareil, et le garde. */
export async function associer(code: string, nom: string, personne: string): Promise<void> {
  const res = await fetch("/api/associer", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ code, nom, personne }),
  }).catch(() => {
    throw new Error(tr("Binome ne répond pas : vérifie qu'il tourne, et que cet appareil est sur le même réseau."));
  });
  if (!res.ok) throw new Error(await res.text());
  garderJeton((await res.json()).jeton);
  setLocalName(personne);
}

/** Le nom du PC à proposer : celui déjà réglé, ou celui qui a été trouvé. */
export function nomPropose(
  e: Pick<EtatAcces, "adresses" | "tailscale" | "reglages">,
  mode: AccesDistant["mode"],
): string {
  if (e.reglages.mode === mode && e.reglages.nom) return e.reglages.nom;
  return (mode === "tailscale" ? e.tailscale.nom : e.adresses[0]) ?? "";
}

/** Ce qui manque pour utiliser Tailscale ; `null` : rien. */
export function manque(t: EtatAcces["tailscale"]): "installer" | "connecter" | null {
  if (!t.installe) return "installer";
  return t.nom === null ? "connecter" : null;
}

/** L'appareil qui vient d'être associé. */
export const nouveau = (avant: AppareilAssocie[], apres: AppareilAssocie[]): AppareilAssocie | null =>
  apres.find((a) => !avant.some((b) => b.id === a.id)) ?? null;

/** Ce que l'on perd en se retirant un droit (« droit »), ou l'accès
 * (« retrait »), depuis l'appareil `id` ; et comment revenir. */
export function adieu(quoi: "droit" | "retrait", id: string, appareils: Pick<AppareilAssocie, "id" | "proprietaire">[]): string {
  const perte =
    quoi === "droit"
      ? tr("Cet appareil ne pourra plus associer d'appareil, ni changer les droits, même les siens.")
      : tr("Cet appareil n'entrera plus dans Binome, dès maintenant.");
  const retour = appareils.some((a) => a.proprietaire && a.id !== id)
    ? tr("Un autre appareil à toi pourra revenir là-dessus.")
    : tr("C'est le seul appareil à toi : pour revenir, il faudra la machine où tourne Binome (sur un serveur, sudo binome serveur --associer).");
  return `${perte} ${retour}`;
}

export function vuIlYA(vuLe: string | null, maintenant = Date.now()): string {
  if (vuLe === null) return tr("jamais vu");
  const min = Math.floor((maintenant - Date.parse(vuLe)) / 60_000);
  if (min < 1) return tr("vu à l'instant");
  if (min < 60) return tr("vu il y a {min} min", { min });
  const h = Math.floor(min / 60);
  return h < 24 ? tr("vu il y a {h} h", { h }) : tr("vu il y a {floor} j", { floor: Math.floor(h / 24) });
}
