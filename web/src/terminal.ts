// La carte Terminal vue de l'interface (docs/terminal.md) : ce qui se calcule
// sans la page, et le lien avec le moteur.

import { sessionToken } from "./api";
import { tr } from "./langues/langue";

export const AIDE_TERMINAL_PC =
  tr("Permet d'ouvrir un terminal avec tous tes droits, après un accord à chaque fois. Sans ce réglage, un terminal ne s'ouvre que dans un conteneur.");
export const AIDE_DIAGNOSTICS =
  tr("Les erreurs que voit un serveur de langage (rust-analyzer, pyright ou pylsp, typescript-language-server), s'il est déjà installé là où tourne le projet. Il prend de la mémoire tant qu'il sert.");

export type Lieu = { sorte: "projet" } | { sorte: "agent"; id: string } | { sorte: "pc" };

/** Où un terminal peut s'ouvrir (`GET …/terminal/{carte}`). */
export interface Lieux {
  conteneur: boolean;
  /** Pourquoi le projet n'a pas de conteneur ; `null` : ils sont coupés. */
  raison: string | null;
  agents: { id: string; nom: string }[];
  pc: boolean;
}

/** Le terminal d'une carte, ouvert ou fini. */
export interface EtatTerminal {
  lieu: Lieu;
  nom: string;
  phase: "preparation" | "ouvert" | "fini";
  code: number | null;
  raison: string | null;
}

export interface Taille {
  cols: number;
  rows: number;
}

/** Cette carte est-elle un terminal ? */
export function estTerminal(el: { manifeste?: unknown }): boolean {
  return (el.manifeste as { terminal?: unknown } | null | undefined)?.terminal === true;
}

/** Une carte Terminal du projet, celle du canevas affiché d'abord. */
export function carteTerminal(elements: Record<string, { canvas: string; manifeste?: unknown }>, canevas: string): string | null {
  const ids = Object.keys(elements).filter((id) => estTerminal(elements[id]));
  return ids.find((id) => elements[id].canvas === canevas) ?? ids[0] ?? null;
}

/** Ce que la barre dit d'un terminal. */
export function direTerminal(t: EtatTerminal): string {
  if (t.phase === "preparation") return tr("{nom} : préparation…", { nom: t.nom });
  if (t.phase === "ouvert") return t.nom;
  if (t.raison) return t.raison;
  return t.code ? tr("Terminé (code {code})", { code: t.code }) : tr("Terminé");
}

/** Une réponse de xterm à une question du shell, plutôt qu'une frappe. Les
 * touches fléchées s'écrivent pareil : elles attendront une fraction de seconde. */
export function estReponse(texte: string): boolean {
  return texte.startsWith("\x1b");
}

export type GesteTouche = "copier" | "coller" | "sortir" | "rien" | "shell";

/** Ce que fait une touche : au shell, sauf copier, coller et rendre le clavier.
 * « rien » : elle n'est pas à lui (l'arrêt d'urgence). */
export function gesteTouche(
  e: Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "metaKey" | "shiftKey" | "defaultPrevented">,
  choisi: boolean,
): GesteTouche {
  if (e.defaultPrevented) return "rien";
  if (e.key === "Escape" && e.shiftKey) return "sortir";
  const lettre = e.key.toLowerCase();
  if (e.altKey || e.ctrlKey === e.metaKey) return "shell";
  if (lettre === "v") return "coller";
  // Sans rien de choisi, Ctrl+C interrompt, comme partout.
  if (lettre === "c" && (choisi || e.shiftKey || e.metaKey)) return "copier";
  return "shell";
}

/** Les touches que n'a pas un clavier de téléphone, et ce qu'elles envoient. */
export const TOUCHES: { nom: string; titre: string; envoi: string }[] = [
  { nom: tr("Échap"), titre: tr("Échap"), envoi: "\x1b" },
  { nom: "Tab", titre: tr("Tabulation"), envoi: "\t" },
  { nom: "Ctrl+C", titre: tr("Interrompre"), envoi: "\x03" },
  { nom: "Ctrl+D", titre: tr("Fin de saisie"), envoi: "\x04" },
  { nom: "↑", titre: tr("Haut"), envoi: "\x1b[A" },
  { nom: "↓", titre: tr("Bas"), envoi: "\x1b[B" },
  { nom: "←", titre: tr("Gauche"), envoi: "\x1b[D" },
  { nom: "→", titre: tr("Droite"), envoi: "\x1b[C" },
];

/** Le canevas réduit ou grossit la carte ; le terminal compte en pixels à lui.
 * L'endroit du clic, tel qu'il le verrait à taille réelle. */
export function redresser(point: number, bord: number, echelle: number): number {
  return bord + (point - bord) / echelle;
}

/** Les couleurs du terminal, prises aux jetons du thème. */
export const COULEURS: Record<string, string> = {
  background: "--surface-1",
  foreground: "--text",
  cursor: "--accent-ink",
  cursorAccent: "--surface-1",
  black: "--surface-2",
  red: "--danger",
  green: "--success",
  yellow: "--warning",
  blue: "--presence-7",
  magenta: "--presence-5",
  cyan: "--presence-6",
  white: "--text-dim",
  brightBlack: "--line-strong",
  brightRed: "--presence-1",
  brightGreen: "--success",
  brightYellow: "--presence-2",
  brightBlue: "--presence-3",
  brightMagenta: "--presence-8",
  brightCyan: "--presence-6",
  brightWhite: "--text",
};

type LieuPage = Pick<Location, "protocol" | "host">;

/** L'adresse d'un terminal du moteur, avec le jeton. */
export function urlPrise(chemin: string, loc: LieuPage = location): string {
  const proto = loc.protocol === "https:" ? "wss" : "ws";
  return `${proto}://${loc.host}/ws/${chemin}?token=${sessionToken()}`;
}

export const urlTerminal = (projet: string, carte: string, loc?: LieuPage) => urlPrise(`projects/${projet}/terminal/${carte}`, loc);

const REPRISE_MS = 2000;

/** Suit un terminal du moteur ; une coupure se répare d'elle-même. */
export function suivreTerminal(
  url: string,
  sur: {
    etat: (t: EtatTerminal | null) => void;
    /** Ce qui suit repart de zéro ; c'est du passé, jusqu'à `direct`. */
    rejoue: () => void;
    direct: () => void;
    sortie: (octets: Uint8Array) => void;
    liee: (oui: boolean) => void;
  },
) {
  let prise: WebSocket;
  let fini = false;
  let reprise: ReturnType<typeof setTimeout>;
  const envoyer = (m: string | Uint8Array<ArrayBuffer>) => {
    if (prise.readyState === WebSocket.OPEN) prise.send(m);
  };
  const relier = () => {
    prise = new WebSocket(url);
    prise.binaryType = "arraybuffer";
    prise.onopen = () => sur.liee(true);
    prise.onmessage = ({ data }) => {
      if (typeof data !== "string") return sur.sortie(new Uint8Array(data));
      const m = JSON.parse(data) as { t: "etat"; terminal: EtatTerminal | null } | { t: "rejoue" | "direct" };
      if (m.t === "etat") sur.etat(m.terminal);
      else sur[m.t]();
    };
    prise.onclose = () => {
      if (fini) return;
      sur.liee(false);
      reprise = setTimeout(relier, REPRISE_MS);
    };
  };
  relier();
  return {
    taper: (texte: string) => envoyer(new TextEncoder().encode(texte)),
    /** Des octets tels quels (la souris d'un vieux programme). */
    octets: (texte: string) => envoyer(Uint8Array.from(texte, (c) => c.charCodeAt(0))),
    tailler: (t: Taille) => envoyer(JSON.stringify({ cols: t.cols, rows: t.rows })),
    fermer() {
      fini = true;
      clearTimeout(reprise);
      prise.close();
    },
  };
}
