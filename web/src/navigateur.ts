// Le navigateur des agents vu de l'interface (docs/navigateur.md) : ce qui se
// calcule sans la page, et la liaison avec le moteur.

import { wsUrl } from "./api";
import { tr } from "./langues/langue";

/** Le navigateur montré, tel que le moteur l'envoie. */
export interface VuNavigateur {
  agent: string;
  adresse: string;
  titre: string;
  charge: boolean;
  injoignable: boolean;
  onglets: { id: string; titre: string; actif: boolean }[];
  taille: { nom: string; largeur: number; hauteur: number };
  /** L'humain a la main ; l'agent attend. */
  humain: boolean;
  /** La question que pose la page (une fenêtre « confirm »). */
  question: string | null;
  /** Les domaines que la page n'a pas pu joindre. */
  bloques: string[];
}

export interface EtatNavigateurs {
  type: "etat";
  /** Les agents dont le navigateur est ouvert. */
  ouverts: string[];
  vu: VuNavigateur | null;
}

export type Geste =
  | { type: "voir"; agent: string }
  | { type: "main"; prendre: boolean; nom: string }
  | { type: "aller"; agent: string; adresse: string }
  | { type: "retour" | "avancer" | "recharger" | "fermer" }
  | { type: "onglet" | "fermerOnglet"; id: string }
  | { type: "taille"; nom: string }
  | { type: "autoriser"; domaines: string[] }
  | { type: "repondre"; accepter: boolean }
  | { type: "souris"; genre: "bouge" | "appuie" | "relache"; x: number; y: number; clics?: number }
  | { type: "souris"; genre: "roule"; x: number; y: number; dx: number; dy: number }
  | { type: "touche"; nom: string }
  | { type: "texte"; texte: string };

/** Cette carte montre-t-elle le navigateur des agents ? */
export function estNavigateur(el: { manifeste?: unknown }): boolean {
  return (el.manifeste as { navigateur?: unknown } | null | undefined)?.navigateur === true;
}

export const urlNavigateur = (projet: string, loc?: Pick<Location, "protocol" | "host">) =>
  wsUrl(projet, loc).replace("/ws/projects/", "/ws/navigateur/");

export function dire(vu: VuNavigateur | null, agent: string): string {
  if (!vu) return tr("Fermé");
  if (vu.humain) return tr("Tu as la main");
  if (vu.charge) return tr("Se charge");
  return vu.injoignable ? tr("Page injoignable") : tr("{agent} a la main", { agent });
}

/** L'agent dont l'humain ouvre le navigateur, tant qu'il n'a pas choisi. */
export function parDefaut(agents: { id: string }[], montre: string | null): string {
  return (agents.find((a) => a.id === montre) ?? agents[0])?.id ?? "";
}

/** Le point de la page sous le curseur ; `null` à côté de l'image. */
export function pointDansLaPage(
  image: { left: number; top: number; width: number; height: number },
  taille: { largeur: number; hauteur: number },
  clientX: number,
  clientY: number,
): { x: number; y: number } | null {
  const x = (clientX - image.left) / image.width;
  const y = (clientY - image.top) / image.height;
  // Une image vide donne NaN, qui n'est pas dedans non plus.
  if (!(x >= 0 && x <= 1 && y >= 0 && y <= 1)) return null;
  return { x: Math.round(x * taille.largeur), y: Math.round(y * taille.hauteur) };
}

const NOMMEES = [
  "Backspace",
  "Tab",
  "Enter",
  "Escape",
  "PageUp",
  "PageDown",
  "End",
  "Home",
  "ArrowLeft",
  "ArrowUp",
  "ArrowRight",
  "ArrowDown",
  "Delete",
];

/** La touche à envoyer à la page, nommée comme l'attend le moteur ; `null` :
 * elle reste au champ (composition, collage) ; « sortir » : rendre le clavier. */
export function gesteClavier(
  e: Pick<
    KeyboardEvent,
    "key" | "ctrlKey" | "altKey" | "metaKey" | "shiftKey" | "isComposing" | "getModifierState"
  >,
): string | null {
  const ecrit = [...e.key].length === 1;
  if (e.isComposing || !(ecrit || NOMMEES.includes(e.key))) return null;
  if (e.key === "Escape" && e.shiftKey) return "sortir";
  const nom = e.key === " " ? "Space" : e.key;
  if (e.getModifierState("AltGraph")) return nom;
  const commande = e.ctrlKey || e.metaKey;
  if (commande && nom.toLowerCase() === "v") return null;
  const avec = [
    e.ctrlKey && "Control",
    e.altKey && "Alt",
    e.metaKey && "Meta",
    // La majuscule est déjà dans la lettre.
    e.shiftKey && (commande || !ecrit) && "Shift",
  ].filter(Boolean);
  return [...avec, nom].join("+");
}

const REPRISE_MS = 2000;

/** Suit le navigateur des agents ; une coupure se répare d'elle-même. */
export function suivre(
  url: string,
  sur: {
    etat: (e: EtatNavigateurs) => void;
    image: (i: Blob) => void;
    erreur: (texte: string) => void;
    liee: (oui: boolean) => void;
  },
) {
  let prise: WebSocket;
  let fini = false;
  let voulu: Geste | null = null;
  let reprise: ReturnType<typeof setTimeout>;
  const dire = (g: Geste) => {
    if (g.type === "voir") voulu = g;
    if (prise.readyState === WebSocket.OPEN) prise.send(JSON.stringify(g));
  };
  const relier = () => {
    prise = new WebSocket(url);
    prise.binaryType = "blob";
    prise.onopen = () => {
      sur.liee(true);
      if (voulu) dire(voulu);
    };
    prise.onmessage = ({ data }) => {
      if (typeof data !== "string") return sur.image(data);
      let m: EtatNavigateurs | { type: "erreur"; texte: string };
      try {
        m = JSON.parse(data);
      } catch {
        return;
      }
      if (m.type === "etat") sur.etat(m);
      else if (m.type === "erreur") sur.erreur(m.texte);
    };
    prise.onclose = () => {
      if (fini) return;
      sur.liee(false);
      reprise = setTimeout(relier, REPRISE_MS);
    };
  };
  relier();
  return {
    dire,
    fermer() {
      fini = true;
      clearTimeout(reprise);
      prise.close();
    },
  };
}
