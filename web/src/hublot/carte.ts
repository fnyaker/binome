// La carte Hublot vue de l'interface (docs/hublot.md, § 5 et 6) : ses réglages,
// la liaison avec le moteur, et ce qui se dit à l'humain.

import { wsUrl } from "../api";
import type { EtatBackend } from "../backend";
import { agentDe } from "../chat";
import type { CodeErreur, Transport } from "./flux";
import type { Qualite } from "./messages";
import { tr } from "../langues/langue";

type Objet = Record<string, unknown>;
const objet = (v: unknown): Objet => (typeof v === "object" && v !== null && !Array.isArray(v) ? (v as Objet) : {});

/** Cette carte est-elle un bureau Hublot ? */
export function estHublot(el: { manifeste?: unknown }): boolean {
  const { hublot } = objet(objet(el.manifeste).backend);
  return !!hublot && objet(hublot) === hublot;
}

// ---- Les réglages -----------------------------------------------------------

export const DIRECTS = ["demande", "visible", "agent"] as const;
export type Direct = (typeof DIRECTS)[number];
export interface Taille {
  largeur: number;
  hauteur: number;
}
/** Ce qui se règle sans rouvrir le bureau : l'état de la carte. */
export interface Reglages {
  taille: Taille;
  qualite: Qualite;
  direct: Direct;
}

export const MIN: Taille = { largeur: 320, hauteur: 240 };
export const MAX: Taille = { largeur: 3840, hauteur: 2160 };

const entier = (v: unknown, min: number, max: number): v is number => Number.isInteger(v) && (v as number) >= min && (v as number) <= max;
const parmi = <T extends string>(liste: readonly T[], v: unknown): T => (liste.includes(v as T) ? (v as T) : liste[0]);

function lireTaille(v: unknown): Taille {
  const lue = /^(\d+)x(\d+)$/.exec(String(v));
  const [largeur, hauteur] = [Number(lue?.[1]), Number(lue?.[2])];
  const bonne = entier(largeur, MIN.largeur, MAX.largeur) && entier(hauteur, MIN.hauteur, MAX.hauteur);
  return bonne ? { largeur, hauteur } : { largeur: 1280, hauteur: 800 };
}

function lireQualite(v: unknown): Qualite {
  const { mode, images, debit, nettete } = objet(v);
  const bonne = mode === "manuelle" && entier(images, 1, 60) && (debit === 0 || entier(debit, 100, 50_000)) && entier(nettete, 10, 45);
  return bonne ? { mode, images, debit, nettete } : { mode: "auto" };
}

export function lireReglages(etat: unknown): Reglages {
  const { taille, qualite, direct } = objet(etat);
  return { taille: lireTaille(taille), qualite: lireQualite(qualite), direct: parmi(DIRECTS, direct) };
}

/** La taille telle que l'état la garde, ramenée à ce que le bureau accepte ;
 * `null` : ce ne sont pas des nombres. */
export function ecrireTaille(largeur: number, hauteur: number): string | null {
  if ([largeur, hauteur].some(Number.isNaN)) return null;
  const pair = (n: number, min: number, max: number) => 2 * Math.floor(Math.min(max, Math.max(min, n)) / 2);
  return `${pair(largeur, MIN.largeur, MAX.largeur)}x${pair(hauteur, MIN.hauteur, MAX.hauteur)}`;
}

/** Ce qui rouvre le bureau : le manifeste de la carte. */
export interface ReglagesBureau {
  /** La commande lancée à l'ouverture ; vide : rien. */
  depart: string;
  paquets: string[];
  /** En minutes ; `null` : ce que choisit Binome. */
  veille: number | null;
  reseau: boolean;
  projet: (typeof PROJETS)[number];
  vie: (typeof VIES)[number];
}
export const PROJETS = ["aucun", "lire", "ecrire"] as const;
export const VIES = ["vue", "ouverte", "toujours"] as const;
const DEPART = "foot";

export function lireManifeste(manifeste: unknown): ReglagesBureau {
  const b = objet(objet(manifeste).backend);
  const { depart, paquets } = objet(b.hublot);
  return {
    depart: typeof depart === "string" ? depart : DEPART,
    paquets: Array.isArray(paquets) ? paquets.filter((p) => typeof p === "string") : [],
    veille: entier(b.veille, 1, Infinity) ? b.veille : null,
    reseau: b.reseau === true,
    projet: parmi(PROJETS, b.projet),
    vie: parmi(VIES, b.vie),
  };
}

/** Le manifeste avec ces réglages. Une valeur par défaut ne s'écrit pas, le
 * reste ne change pas. */
export function ecrireManifeste(manifeste: unknown, r: ReglagesBureau): Objet {
  const m = objet(manifeste);
  const poser = (o: Objet, cle: string, valeur: unknown, defaut: boolean) => {
    if (defaut) delete o[cle];
    else o[cle] = valeur;
  };
  const backend = { ...objet(m.backend) };
  const hublot = { ...objet(backend.hublot) };
  poser(hublot, "depart", r.depart, r.depart === DEPART);
  poser(hublot, "paquets", r.paquets, r.paquets.length === 0);
  poser(backend, "veille", r.veille, r.veille === null);
  poser(backend, "reseau", true, !r.reseau);
  poser(backend, "projet", r.projet, r.projet === PROJETS[0]);
  poser(backend, "vie", r.vie, r.vie === VIES[0]);
  return { ...m, backend: { ...backend, hublot } };
}

export const lirePaquets = (texte: string): string[] => [...new Set(texte.split(/[\s,]/).filter(Boolean))];

/** Les choix d'une liste, et la valeur en cours si elle n'en est pas. */
export function avecCourante<T>(choix: [T, string][], valeur: T, dire: (v: T) => string): [T, string][] {
  return choix.some(([v]) => v === valeur) ? choix : [...choix, [valeur, dire(valeur)]];
}

// ---- Ce que dit le moteur ---------------------------------------------------

export interface EtatLien {
  ouvert: boolean;
  main: null | { sorte: "humain"; nom: string; moi: boolean } | { sorte: "agent"; id: string };
  /** Un agent attend que l'humain rende la main. */
  attend: boolean;
  /** L'agent qui vient de s'en servir. */
  agent: string | null;
}
export const FERME: EtatLien = { ouvert: false, main: null, attend: false, agent: null };

/** L'agent qui se sert du bureau. */
export const occupant = (e: EtatLien): string | null => (e.main?.sorte === "agent" ? e.main.id : e.agent);

export function direMain(e: EtatLien, nomDe: (agent: string) => string): string | null {
  if (e.main?.sorte === "humain") return e.main.moi ? tr("Tu as la main") : tr("{nom} a la main", { nom: e.main.nom });
  if (e.main) return tr("{nomDe} a la main", { nomDe: nomDe(agentDe(e.main.id)) });
  return e.agent === null ? null : tr("{nomDe} s'en sert", { nomDe: nomDe(agentDe(e.agent)) });
}

/** Faut-il le direct maintenant ? */
export function fautDirect(r: {
  direct: Direct;
  /** Ce que l'humain a demandé sur la carte ; `null` : rien. */
  clic: boolean | null;
  visible: boolean;
  /** Un agent s'en sert. */
  agent: boolean;
  /** Cette page a la main. */
  main: boolean;
}): boolean {
  if (r.main) return true;
  return r.visible && (r.clic ?? (r.direct === "visible" || (r.direct === "agent" && r.agent)));
}

/** Pourquoi le bureau ne se montre pas, et ce que l'humain peut y faire. */
export interface Situation {
  titre: string;
  detail?: string;
  bouton?: { libelle: string; geste: "vue" | "relancer" };
}

const SITUATIONS: Record<EtatBackend["phase"], Situation> = {
  arrete: { titre: tr("Le bureau est éteint."), bouton: { libelle: tr("Rallumer"), geste: "vue" } },
  accord: { titre: tr("Ce bureau attend ton accord."), detail: tr("La demande t'attend dans la conversation.") },
  preparation: { titre: tr("Le bureau s'allume…") },
  marche: { titre: tr("Le bureau s'ouvre…") },
  echec: { titre: tr("Le bureau n'a pas pu s'allumer."), bouton: { libelle: tr("Réessayer"), geste: "relancer" } },
  refuse: { titre: tr("Tu as refusé ce que ce bureau demande."), bouton: { libelle: tr("Redemander"), geste: "relancer" } },
};

export function situation(ouvert: boolean, b: EtatBackend | null): Situation | null {
  if (ouvert) return null;
  if (!b) return { titre: tr("Un instant…") };
  const s = SITUATIONS[b.phase];
  if (!b.raison || s.detail) return s;
  const detail = b.raison[0].toUpperCase() + b.raison.slice(1).replace(/([^.…])$/, "$1.");
  // Arrêté par l'humain, le bureau ne repart pas d'un simple signe de la page.
  return { ...s, detail, ...(b.phase === "arrete" && { bouton: { libelle: tr("Rallumer"), geste: "relancer" } }) };
}

const ERREURS: Record<CodeErreur, string> = {
  decodage: tr("Ce navigateur ne sait pas lire l'image du bureau."),
  toile: tr("Ce navigateur n'arrive pas à dessiner l'image du bureau."),
  ferme: tr("Le bureau s'est fermé avant de répondre."),
  bureau: tr("Le bureau a refusé"),
};

/** Les refus que le bureau et `binome-hublot` écrivent en français : ils ne
 * connaissent pas la langue. */
const refus = (): Record<string, string> => ({
  "Prends d'abord la main.": tr("Prends d'abord la main."),
  "Cette demande n'est pas pour une page.": tr("Cette demande n'est pas pour une page."),
  "Capture trop lourde : demander une zone plus petite.": tr("Capture trop lourde : demander une zone plus petite."),
});

export function direErreur(e: unknown): string {
  const { code, detail } = objet(e) as { code?: CodeErreur; detail?: string };
  if (code === "bureau") return ERREURS.bureau + (detail ? ` : ${refus()[detail] ?? detail}` : ".");
  return code ? ERREURS[code] : tr("L'image du bureau n'a pas pu s'afficher.");
}

// ---- La liaison -------------------------------------------------------------

export const urlHublot = (projet: string, carte: string, loc?: Pick<Location, "protocol" | "host">) =>
  wsUrl(`${encodeURIComponent(projet)}/${encodeURIComponent(carte)}`, loc).replace("/ws/projects/", "/ws/hublot/");

export const REPRISE_MS = 500;
export const REPRISE_MAX_MS = 8000;

/** Suit le bureau d'une carte ; une coupure se répare d'elle-même. */
export function relierHublot(
  url: string,
  sur: {
    etat(e: EtatLien): void;
    /** Un transport neuf quand le bureau s'ouvre, `null` quand il se ferme. */
    transport(t: Transport | null): void;
    erreur(texte: string): void;
    liee(oui: boolean): void;
  },
) {
  let prise: WebSocket;
  let liee = false;
  let fini = false;
  let attente = REPRISE_MS;
  let reprise: ReturnType<typeof setTimeout>;
  let transport: Transport | null = null;

  const ouvrir = () => {
    const neuf: Transport = {
      envoyer: (octets) => {
        if (transport === neuf) prise.send(octets);
      },
      surMessage: null,
      surFermeture: null,
    };
    transport = neuf;
    sur.transport(neuf);
  };
  const couper = () => {
    if (!transport) return;
    const avant = transport;
    transport = null;
    avant.surFermeture?.();
    sur.transport(null);
  };
  /** Le moteur parle d'abord : la liaison est bonne à son premier état. */
  const recevoir = (m: ({ type: "etat" } & EtatLien) | { type: "erreur"; texte: string } | null) => {
    if (m?.type === "erreur") return sur.erreur(m.texte);
    if (m?.type !== "etat") return;
    if (!liee) sur.liee(true);
    liee = true;
    attente = REPRISE_MS;
    const { type: _, ...etat } = m;
    sur.etat(etat);
    if (!etat.ouvert) couper();
    else if (!transport) ouvrir();
  };
  const relier = () => {
    prise = new WebSocket(url);
    prise.binaryType = "arraybuffer";
    prise.onmessage = ({ data }) => {
      if (typeof data !== "string") return transport?.surMessage?.(new Uint8Array(data));
      let m = null;
      try {
        m = JSON.parse(data);
      } catch {
        // Illisible : rien à en tirer.
      }
      recevoir(m);
    };
    prise.onclose = () => {
      liee = false;
      // D'abord : plus rien ne doit partir par cette prise.
      couper();
      if (fini) return;
      sur.liee(false);
      sur.etat(FERME);
      reprise = setTimeout(relier, attente);
      attente = Math.min(2 * attente, REPRISE_MAX_MS);
    };
  };
  relier();
  return {
    main(prendre: boolean, nom: string) {
      if (liee) prise.send(JSON.stringify({ type: "main", prendre, nom }));
    },
    fermer() {
      fini = true;
      clearTimeout(reprise);
      prise.close();
    },
  };
}
