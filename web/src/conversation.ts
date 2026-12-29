// La conversation vocale continue côté page (docs/conversation-vocale.md) : la
// page envoie le son du micro et montre ce que le moteur en fait. L'écoute, le
// découpage et l'envoi sont dans le moteur, en Rust.

import { type LocalServer, wsUrl } from "./api";
import type { ChatMessage } from "./chat";
import { insertText } from "./voix";
import { tr } from "./langues/langue";

export type Mode = "demander" | "noter";

/** Le temps écoulé depuis la fin de la phrase, en ms, à chaque étape. */
export interface Etapes {
  transcrite: number;
  finie: number;
  condensee: number | null;
  envoyee: number;
}

/** Ce que dit le moteur (crates/binome-server/src/conversation.rs). */
export type Evenement =
  | { type: "pret"; avis: string | null }
  | {
      type: "etat";
      parle: boolean;
      transcrit: boolean;
      etape: "ecoute" | "retenue" | "depart";
      delai: number | null;
      brut: string;
      texte: string | null;
    }
  | { type: "envoyee" | "notee"; message: string; texte: string; etapes: Etapes }
  | { type: "arret" | "fini" }
  | { type: "avis" | "erreur"; texte: string };

/** Ce que montre l'interface. */
export interface Vu {
  prete: boolean;
  finie: boolean;
  parle: boolean;
  transcrit: boolean;
  etape: "ecoute" | "retenue" | "depart";
  /** Le délai qui court avant l'envoi. */
  delai: number | null;
  brut: string;
  /** Le texte qui part, une fois condensé. */
  texte: string | null;
  /** Un ennui à dire. */
  avis: string | null;
  /** Ce qui vient d'être fait. */
  fait: string | null;
  /** La dernière demande envoyée. */
  derniere: { message: string; etapes: Etapes } | null;
}

export const DEPART: Vu = {
  prete: false,
  finie: false,
  parle: false,
  transcrit: false,
  etape: "ecoute",
  delai: null,
  brut: "",
  texte: null,
  avis: null,
  fait: null,
  derniere: null,
};

/** La demande est partie : son texte n'est plus à rendre. */
const PARTIE = { brut: "", texte: null };

export function appliquer(v: Vu, e: Evenement): Vu {
  switch (e.type) {
    case "pret":
      return { ...v, prete: true, avis: e.avis };
    case "etat": {
      const { type: _, ...etat } = e;
      return { ...v, ...etat, fait: e.brut === "" ? v.fait : null };
    }
    case "envoyee":
      return { ...v, ...PARTIE, avis: null, fait: null, derniere: { message: e.message, etapes: e.etapes } };
    case "notee":
      return { ...v, ...PARTIE, avis: null, fait: tr("Noté dans la carte Idées : « {texte} »", { texte: e.texte }), derniere: null };
    case "arret":
      return { ...v, fait: tr("Agents arrêtés.") };
    case "avis":
      return { ...v, avis: e.texte };
    case "erreur":
      return { ...v, finie: true, avis: e.texte };
    case "fini":
      return { ...v, finie: true };
  }
}

export function libelle(v: Vu): string {
  if (!v.prete) return tr("Ouverture du micro…");
  if (v.parle) return tr("Tu parles…");
  if (v.transcrit) return tr("Je transcris…");
  if (v.etape === "retenue") return tr("J'attends la suite, prends ton temps.");
  if (v.etape === "depart") return v.texte === null ? tr("Je condense…") : tr("Ça part…");
  return v.brut === "" ? tr("J'écoute.") : tr("J'écoute la suite…");
}

/** Il y a une demande à annuler ou à envoyer, même pas encore transcrite. */
export const enCours = (v: Vu) => v.brut !== "" || v.parle || v.transcrit;

/** La conversation se ferme, `coupee` par le réseau ou finie par le moteur : le
 * texte transcrit qui n'est pas parti, à remettre dans le champ, et l'avis. */
export function fermeture(v: Vu, coupee: boolean): { texte: string; avis: string | null } {
  const avis = [coupee ? tr("La connexion avec Binome s'est coupée.") : v.avis];
  if (v.brut !== "") avis.push(tr("Ta demande n'est pas partie : elle est dans le champ, relis-la avant de l'envoyer."));
  if (v.parle || v.transcrit) avis.push(tr("Ta dernière phrase n'était pas transcrite : redis-la."));
  return { texte: v.brut, avis: avis.filter((a) => a !== null).join(" ") || null };
}

/** Le champ, avec ce texte à la suite de ce que l'humain y a déjà écrit. */
export const remettre = (champ: string, texte: string) => insertText(champ, champ.length, texte).text;

export const secondes = (ms: number) => `${(ms / 1000).toFixed(1).replace(".", ",")} s`;

/** Le délai de la dernière demande ; `premier` : ms entre l'envoi et le premier
 * mot de l'agent, `null` s'il n'est pas venu. */
export function delai(e: Etapes, premier: number | null): string {
  const etapes = [`transcrite ${secondes(e.transcrite)}`, `pause ${secondes(e.finie)}`];
  if (e.condensee !== null) etapes.push(tr("condensée {secondes}", { secondes: secondes(e.condensee) }));
  if (premier === null) return tr("Envoyée {secondes} après ta phrase ({etapes}).", { secondes: secondes(e.envoyee), etapes: etapes.join(", ") });
  etapes.push(tr("envoyée {secondes}", { secondes: secondes(e.envoyee) }));
  return tr("Premier mot {secondes} après ta phrase ({etapes}).", { secondes: secondes(e.envoyee + premier), etapes: etapes.join(", ") });
}

/** Un agent a commencé à répondre après ce message, dans le même canal. */
export function premierMot(messages: ChatMessage[], id: string): boolean {
  const i = messages.findIndex((m) => m.id === id);
  if (i < 0) return false;
  const canal = messages[i].channel;
  return messages.slice(i + 1).some((m) => m.channel === canal && m.authorKind === "agent" && m.text !== "");
}

export const adresse = (projet: string, loc?: Pick<Location, "protocol" | "host">) =>
  wsUrl(projet, loc).replace("/ws/projects/", "/ws/voix/");

/** Un message dit à voix haute : son texte exact s'il a été condensé. */
export function dictee(m: ChatMessage): { exact: string | null } | null {
  if (m.dictee == null) return null;
  return { exact: m.dictee === m.text ? null : m.dictee };
}

export const phrases = (liste: string[]) => liste.join(", ");
export const mots = (saisie: string) =>
  saisie
    .split(",")
    .map((m) => m.trim())
    .filter((m) => m !== "");

/** Les modèles qui peuvent condenser : ceux des serveurs locaux du PC. */
export function condenseurs(serveurs: LocalServer[], choisi: string): { valeur: string; libelle: string }[] {
  const trouves = serveurs.flatMap((s) => s.models.map((m) => ({ valeur: `${s.id}/${m}`, libelle: `${m} (${s.name})` })));
  if (choisi === "" || trouves.some((t) => t.valeur === choisi)) return trouves;
  return [...trouves, { valeur: choisi, libelle: tr("{choisi} (introuvable)", { choisi }) }];
}
