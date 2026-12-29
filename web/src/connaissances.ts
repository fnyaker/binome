// La carte Connaissances vue de l'interface (docs/connaissances.md) : les types
// du moteur (§ 7) et ce qui se calcule sans la page.

import { etiquette, versEndroit } from "./annotations";
import type { VoiceModel } from "./api";
import { type ContextItem, FIL } from "./chat";
import type { NomIcone } from "./components/Icone";
import type { Endroit } from "./fichier";
import { ilYA } from "./quand";
import type { SouvenirJSON } from "./schema";
import { region, tr, trn } from "./langues/langue";

export type TypeSource = "fichier" | "carte" | "document" | "message" | "memoire" | "conversation";

export interface Resultat {
  ref: string;
  type: TypeSource;
  titre: string;
  extrait: string;
  /** Les mots trouvés, en unités UTF-16 dans l'extrait. */
  marques: [number, number][];
  chemin: string | null;
  lignes: [number, number] | null;
  page: number | null;
  canevas: string | null;
  /** L'id de la carte, du document, du message, de la note ou de la conversation importée. */
  cible: string | null;
  auteur: string | null;
  quand: string | null;
  par: ("mots" | "sens")[];
}

export interface EtatConnaissances {
  actif: boolean;
  passages: number;
  /** Ce qui reste à lire. */
  reste: number;
  plein: boolean;
  sens: "absent" | "installation" | "calcul" | "pret" | "eteint";
  sensReste: number;
  ecartes: { raison: string; nombre: number }[];
  erreur: string | null;
}

/** Une note de la mémoire du projet. */
export type Souvenir = SouvenirJSON & { id: string };

export interface MessageConnaissances {
  type: "connaissances";
  etat: EtatConnaissances;
  /** La mémoire a changé. */
  memoire: boolean;
}

export const SOURCES: { type: TypeSource; nom: string; icone: NomIcone }[] = [
  { type: "fichier", nom: tr("Fichiers"), icone: "document" },
  { type: "carte", nom: tr("Cartes"), icone: "carte" },
  { type: "document", nom: tr("Documents"), icone: "journal" },
  { type: "message", nom: tr("Messages"), icone: "fil" },
  { type: "memoire", nom: tr("Mémoire"), icone: "idee" },
  { type: "conversation", nom: tr("ChatGPT et Claude"), icone: "fil" },
];

export function estConnaissances(el: { manifeste?: unknown }): boolean {
  return (el.manifeste as { connaissances?: unknown } | null | undefined)?.connaissances === true;
}

/** La carte où chercher : celle du canevas affiché d'abord. */
export function carteConnaissances(elements: Record<string, { canvas: string; manifeste?: unknown }>, canevas: string): string | null {
  const ids = Object.keys(elements).filter((id) => estConnaissances(elements[id]));
  return ids.find((id) => elements[id].canvas === canevas) ?? ids[0] ?? null;
}

// ---- Un résultat ------------------------------------------------------------

/** L'extrait en morceaux, les mots trouvés à part : c'est du texte, jamais du HTML. */
export function morceaux(extrait: string, marques: [number, number][]): { texte: string; marque: boolean }[] {
  const out: { texte: string; marque: boolean }[] = [];
  let ici = 0;
  const prendre = (fin: number, marque: boolean) => {
    if (fin <= ici) return;
    out.push({ texte: extrait.slice(ici, fin), marque });
    ici = fin;
  };
  for (const [de, a] of [...marques].sort((x, y) => x[0] - y[0])) {
    if (a <= de) continue;
    prendre(Math.min(de, extrait.length), false);
    prendre(Math.min(a, extrait.length), true);
  }
  prendre(extrait.length, false);
  return out;
}

interface Projet {
  canvases: Record<string, { name: string }>;
  documents: Record<string, { section: string }>;
  sections: Record<string, { name: string }>;
}
interface Fil {
  messages: { id: string; channel: string }[];
  channels: { id: string; name: string }[];
}

const nomme = (o: { name: string } | undefined, sinon: string) => (o ? o.name || tr("Sans nom") : sinon);

/** Où se trouve un résultat, en une ligne. */
export function placeDe(r: Resultat, p: Projet, fil: Fil, maintenant = Date.now()): string {
  if (r.type === "fichier") {
    if (!r.chemin) return r.ref;
    if (r.lignes) return `${r.chemin}:${r.lignes[0]}${r.lignes[1] > r.lignes[0] ? `-${r.lignes[1]}` : ""}`;
    return r.page ? `${r.chemin} p.${r.page}` : r.chemin;
  }
  const cible = r.cible ?? "";
  if (r.type === "carte") return nomme(p.canvases[r.canevas ?? ""], tr("Carte"));
  if (r.type === "document") return nomme(p.sections[p.documents[cible]?.section], tr("Document"));
  if (r.type === "conversation") return [r.auteur, r.quand && ilYA(r.quand, maintenant)].filter(Boolean).join(" · ");
  const canal = fil.messages.find((m) => m.id === cible)?.channel;
  const lieu = r.type === "memoire" ? tr("Mémoire") : canal === FIL ? tr("Fil") : nomme(fil.channels.find((c) => c.id === canal), tr("Conversation"));
  return [lieu, r.auteur, r.quand && ilYA(r.quand, maintenant)].filter(Boolean).join(" · ");
}

/** Où mène un résultat. */
export type Cible =
  | { t: "fichier"; chemin: string; endroit?: Endroit }
  | { t: "carte" | "document" | "message" | "memoire"; id: string }
  /** `message` : son rang, à partir de 1. */
  | { t: "conversation"; id: string; message: number };

const lieuDans = (r: Resultat) => ({ ...(r.page && { page: r.page }), ...(r.lignes && { lignes: r.lignes }) });

export function cibleDe(r: Resultat): Cible | null {
  if (r.type === "conversation") return r.cible ? { t: r.type, id: r.cible, message: r.page ?? 1 } : null;
  if (r.type !== "fichier") return r.cible ? { t: r.type, id: r.cible } : null;
  if (!r.chemin) return null;
  return { t: "fichier", chemin: r.chemin, endroit: r.page || r.lignes ? versEndroit(lieuDans(r)) : undefined };
}

/** Pourquoi une source ne peut plus se montrer ; `null` : elle est là. */
export function absente(
  c: Cible,
  la: { elements: Record<string, unknown>; documents: Record<string, unknown> },
): string | null {
  if (c.t === "carte" && !la.elements[c.id]) return tr("Cette carte n'existe plus.");
  if (c.t === "document" && !la.documents[c.id]) return tr("Ce document n'existe plus.");
  return null;
}

/** Le passage à joindre au message, avec de quoi en lire la suite. */
export function citerResultat(r: Resultat): ContextItem {
  const text = tr("{extrait}\n(Source : {ref} ; lire_source donne la suite.)", { extrait: r.extrait, ref: r.ref });
  if (r.type === "fichier" && r.chemin) return { id: r.ref, kind: "code", title: etiquette(r.chemin, lieuDans(r)), text };
  return { id: r.ref, kind: r.type === "document" ? "document" : "note", title: r.titre || r.ref, text };
}

// ---- L'état de l'index ------------------------------------------------------

export function phraseEtat(e: EtatConnaissances): string {
  const { passages: n, reste } = e;
  const lit = reste > 0 && !e.plein;
  if (n === 0) return lit ? tr("Lecture du projet en cours (reste {reste})", { reste }) : tr("Rien à chercher pour l'instant");
  if (e.plein) return trn(n, "{n} passage, index plein", "{n} passages, index plein");
  return lit
    ? trn(n, "{n} passage, lecture en cours (reste {reste})", "{n} passages, lecture en cours (reste {reste})", { reste })
    : trn(n, "{n} passage", "{n} passages");
}

/** Comment la recherche trouve, en ce moment. */
export function phraseSens(e: EtatConnaissances): string {
  if (e.sens === "calcul") return tr("sens en préparation (reste {reste})", { reste: e.sensReste });
  return e.sens === "pret" ? tr("par mots et par sens") : tr("par mots");
}

/** Une raison d'écarter, et combien de fichiers. */
export const phraseEcart = ({ raison, nombre }: EtatConnaissances["ecartes"][number]): string =>
  tr("{raison} : {nombre}", { raison: `${raison.charAt(0).toUpperCase()}${raison.slice(1)}`, nombre: nombre.toLocaleString(region()) });

export const totalEcartes = (e: EtatConnaissances): number => e.ecartes.reduce((n, x) => n + x.nombre, 0);

/** Le modèle qui cherche par le sens, parmi ceux que Binome installe. */
export const modeleSens = (modeles: VoiceModel[]): VoiceModel | undefined => modeles.find((m) => m.usage === "sens");

// ---- Chercher au fil de la frappe -------------------------------------------

/** La pause qui lance la recherche. */
const CALME_MS = 150;

/** Une recherche à la fois : la réponse d'une question dépassée ne compte plus. */
export function creerChercheur<T>(d: {
  chercher: (q: string, types: TypeSource[]) => Promise<T>;
  debut: () => void;
  fin: (r: T) => void;
  echec: (message: string) => void;
}) {
  let tour = 0;
  let attente: ReturnType<typeof setTimeout> | undefined;
  const arreter = () => {
    tour++;
    clearTimeout(attente);
  };
  return {
    arreter,
    demander(q: string, types: TypeSource[], calme = CALME_MS) {
      arreter();
      d.debut();
      const mien = tour;
      attente = setTimeout(
        () =>
          d.chercher(q, types).then(
            (r) => mien === tour && d.fin(r),
            (e: Error) => mien === tour && d.echec(e.message),
          ),
        calme,
      );
    },
  };
}

/** Le résultat où mène une touche, depuis le `i`-ième ; -1 : le champ.
 * `null` : la touche n'est pas pour la liste. */
export function rang(i: number, touche: string, n: number): number | null {
  if (n === 0) return null;
  if (touche === "ArrowDown") return Math.min(i + 1, n - 1);
  if (i < 0) return null;
  const vers: Record<string, number> = { ArrowUp: i - 1, Home: 0, End: n - 1 };
  return vers[touche] ?? null;
}

// ---- La mémoire -------------------------------------------------------------

/** Les notes, les épinglées d'abord, puis les plus récentes. */
export function souvenirs(memoire: Record<string, SouvenirJSON> | undefined): Souvenir[] {
  return Object.entries(memoire ?? {})
    .map(([id, n]) => ({ ...n, id }))
    .sort((a, b) => Number(b.epingle) - Number(a.epingle) || b.quand.localeCompare(a.quand) || a.id.localeCompare(b.id));
}

/** Les limites du moteur (`binome_core::memoire`). */
const NOTES_MAX = 200;
export const TITRE_MAX = 80;
export const TEXTE_MAX = 2000;
/** On le dit quand il en reste moins. */
const PRES_DE_LA_FIN = 200;

const longueur = (t: string) => [...t.trim()].length;

/** Pourquoi une note ne peut pas se garder ; `null` : elle le peut. Pour une
 * nouvelle, `deja` : combien il y en a. */
export function refusNote(titre: string, texte: string, deja = 0): string | null {
  if (deja >= NOTES_MAX) return tr("La mémoire est pleine ({max} notes) : corrige ou oublie une note d'abord.", { max: NOTES_MAX });
  if (!titre.trim()) return tr("Donne-lui un titre.");
  if (!texte.trim()) return tr("Écris ce qu'il faut retenir.");
  if (longueur(titre) > TITRE_MAX) return tr("Titre trop long : {max} caractères au plus.", { max: TITRE_MAX });
  return longueur(texte) > TEXTE_MAX ? tr("Texte trop long : {max} caractères au plus.", { max: TEXTE_MAX }) : null;
}

/** Les caractères qui restent, quand il en reste peu. */
export function reste(texte: string): number | null {
  const n = TEXTE_MAX - longueur(texte);
  return n > PRES_DE_LA_FIN ? null : n;
}

/** Les motifs à écarter, un par ligne. */
export const lignesDe = (texte: string): string[] => texte.split("\n").map((l) => l.trim()).filter(Boolean);

// ---- Ce que montrait la carte -----------------------------------------------

export interface VueConnaissances {
  onglet: "chercher" | "memoire" | "historique";
  q: string;
  types: TypeSource[];
}

const cle = (projet: string, carte: string) => `binome.connaissances.${projet}.${carte}`;

/** La question d'avant se retrouve : ouvrir une source quitte parfois la carte. */
export function vueConnaissancesGardee(projet: string, carte: string): VueConnaissances {
  const depart: VueConnaissances = { onglet: "chercher", q: "", types: [] };
  try {
    return { ...depart, ...JSON.parse(localStorage.getItem(cle(projet, carte))!) };
  } catch {
    return depart;
  }
}

export function garderVueConnaissances(projet: string, carte: string, v: VueConnaissances) {
  try {
    localStorage.setItem(cle(projet, carte), JSON.stringify(v));
  } catch {
    // Stockage plein ou refusé : la carte repart du début, rien de plus.
  }
}
