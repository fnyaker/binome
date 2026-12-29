// La palette (docs/reperes.md § 1), sans la page : classer ce qu'on trouve,
// retenir ce qui sert, dire où l'on peut aller dans un projet.

import type { Entree, Regles } from "./actions";
import { estCadre } from "./cadres";
import { iconeDe } from "./cartes/liste";
import { actionDe } from "./raccourcis";
import { type Rubrique, plier } from "./rubriques";
import { type ProjectJSON, ROOT_CANVAS } from "./schema";
import { lister } from "./signets";
import { type Pression, ecritUnSigne } from "./touches";
import { tr } from "./langues/langue";

const ARRET = "action:arret";

// ---- Classer -----------------------------------------------------------------

/** Le texte plié d'une entrée ne se recalcule pas à chaque frappe. */
const plies = new WeakMap<Entree, { nom: string; reste: string }>();
function plie(e: Entree) {
  let p = plies.get(e);
  // Stryker disable next-line ConditionalExpression: le recalculer donne la même chose, plus lentement
  if (!p) plies.set(e, (p = { nom: plier(e.nom), reste: plier(`${e.mots ?? ""} ${e.detail ?? ""}`) }));
  return p;
}

/** Où `mot` se trouve dans `texte` : 0 au début d'un mot, 1 au milieu, `null` nulle part. */
function ou(texte: string, mot: string): 0 | 1 | null {
  for (let i = texte.indexOf(mot); i >= 0; i = texte.indexOf(mot, i + 1))
    if (i === 0 || !/[\p{L}\p{N}]/u.test(texte[i - 1])) return 0;
  return texte.includes(mot) ? 1 : null;
}

/** Le rang d'une entrée pour ces mots, le plus petit d'abord ; `null` : elle n'y
 * répond pas. Le nom passe avant les autres mots, un début avant un milieu. */
export function rangDe(e: Entree, mots: string[]): number | null {
  const { nom, reste } = plie(e);
  let pire = 0;
  for (const m of mots) {
    const dansNom = ou(nom, m);
    const dansReste = ou(reste, m);
    const r = dansNom ?? (dansReste === null ? null : dansReste + 2);
    if (r === null) return null;
    pire = Math.max(pire, r);
  }
  return pire;
}

export const motsDe = (saisie: string): string[] => plier(saisie).split(/\s+/).filter(Boolean);

/** Les entrées qui répondent à la saisie, les meilleures d'abord ; à égalité,
 * ce qui sert le plus, puis un nom qui commence par toute la saisie, puis l'ordre reçu. */
export function classer(entrees: Entree[], saisie: string, poids: (cle: string) => number): Entree[] {
  const mots = motsDe(saisie);
  const tout = mots.join(" ");
  // Rien d'écrit : un Entrée de trop ne doit pas tout arrêter.
  const recule = (e: Entree) => (mots.length === 0 && e.cle === ARRET ? 1 : 0);
  return entrees
    .map((e) => ({ e, rang: rangDe(e, mots), poids: poids(e.cle), debut: plie(e).nom.startsWith(tout) ? 0 : 1 }))
    .filter((x) => x.rang !== null)
    .sort((a, b) => recule(a.e) - recule(b.e) || a.rang! - b.rang! || b.poids - a.poids || a.debut - b.debut)
    .map((x) => x.e);
}

/** `>` en tête : les actions seules. */
export function lireSaisie(brute: string): { texte: string; actionsSeules: boolean } {
  const s = brute.trim();
  return s.startsWith(">") ? { texte: s.slice(1).trim(), actionsSeules: true } : { texte: s, actionsSeules: false };
}

// ---- Retenir ce qui sert, dans ce navigateur seulement -------------------------

export interface Memoire {
  /** Combien de fois chaque chose a servi, et quand pour la dernière fois. */
  usages: Record<string, { n: number; quand: number }>;
  /** Les derniers endroits ouverts, le plus récent d'abord. */
  endroits: string[];
}

const CLE = "binome.palette";
const USAGES_MAX = 200;
const ENDROITS_MAX = 60;
/** Ce qui n'a plus servi depuis autant pèse deux fois moins. */
const MOITIE_MS = 14 * 86_400_000;

export function lireMemoire(): Memoire {
  try {
    const m = JSON.parse(localStorage.getItem(CLE)!) as Partial<Memoire> | null;
    return { usages: { ...m?.usages }, endroits: Array.isArray(m?.endroits) ? m.endroits : [] };
  } catch {
    // Illisible : comme absente.
    return { usages: {}, endroits: [] };
  }
}

function garder(m: Memoire) {
  try {
    localStorage.setItem(CLE, JSON.stringify(m));
  } catch {
    // Stockage plein ou refusé : rien n'est retenu, rien de plus.
  }
}

export function poidsDe(m: Memoire, maintenant: number): (cle: string) => number {
  return (cle) => {
    const u = m.usages[cle];
    return u ? u.n * 0.5 ** ((maintenant - u.quand) / MOITIE_MS) : 0;
  };
}

/** Ce qui sert remonte, sauf l'arrêt d'urgence : en tête, un Entrée de trop arrêterait tout. */
export function noterUsage(cle: string, maintenant: number) {
  if (cle === ARRET) return;
  const m = lireMemoire();
  const n = poidsDe(m, maintenant)(cle) + 1;
  const usages = Object.entries({ ...m.usages, [cle]: { n, quand: maintenant } });
  usages.sort(([, a], [, b]) => b.quand - a.quand);
  garder({ ...m, usages: Object.fromEntries(usages.slice(0, USAGES_MAX)) });
}

export function noterEndroit(cle: string) {
  const m = lireMemoire();
  garder({ ...m, endroits: [cle, ...m.endroits.filter((c) => c !== cle)].slice(0, ENDROITS_MAX) });
}

// ---- Avant de taper ------------------------------------------------------------

const DEPART_ENDROITS = 5;
const DEPART_ACTIONS = 7;
/** Ce qu'on propose à qui n'a encore rien fait. */
const COURANTES = ["note", "modele", "ecrire", "toutVoir", "revoir", "nouveauProjet", "projetModele", "reglages", "raccourcis"].map((a) => `action:${a}`);

/** Les derniers endroits ouverts, sauf celui où l'on est, puis les actions courantes. */
export function depart(actions: Entree[], lieux: Entree[], m: Memoire, maintenant: number): { lieux: Entree[]; actions: Entree[] } {
  const parCle = new Map(lieux.map((l) => [l.cle, l]));
  const poids = poidsDe(m, maintenant);
  const place = (e: Entree) => {
    const i = COURANTES.indexOf(e.cle);
    return i < 0 ? COURANTES.length : i;
  };
  return {
    lieux: m.endroits
      .flatMap((c) => parCle.get(c) ?? [])
      .filter((l) => !l.ici)
      .slice(0, DEPART_ENDROITS),
    actions: actions
      .filter((a) => poids(a.cle) > 0 || COURANTES.includes(a.cle))
      .sort((a, b) => poids(b.cle) - poids(a.cle) || place(a) - place(b))
      .slice(0, DEPART_ACTIONS),
  };
}

// ---- Où aller dans un projet ---------------------------------------------------

export interface Aller {
  canevas: (id: string) => void;
  carte: (id: string) => void;
  document: (id: string) => void;
  signet: (id: string) => void;
}

const premiereLigne = (t: string) => t.trim().split("\n")[0].trim();
/** Une note entière ne tient pas sur une ligne. */
const NOM_MAX = 120;

export const cleLieu = (projet: string, sorte: keyof Aller, id: string) => `${sorte}:${projet}/${id}`;

/** Les canevas, les signets, les cartes, les cadres et les documents du projet,
 * par leur nom. Un sous-canevas y est une fois : sa tuile n'est pas une carte de plus.
 * Une autre sorte d'endroit s'ajoute ici, avec son geste dans `Aller`. */
export function lieuxDuProjet(projet: string, st: ProjectJSON, ou: { canevas: string; doc: string | null }, aller: Aller): Entree[] {
  const nomCanevas = (id: string | null) => (id && st.canvases[id]?.name) || tr("Sans nom");
  const canevas = Object.entries(st.canvases).map(([id, c]): Entree => ({
    cle: cleLieu(projet, "canevas", id),
    nom: nomCanevas(id),
    icone: "sousCanevas",
    detail: id === ROOT_CANVAS ? tr("Canevas") : tr("Canevas dans {canevas}", { canevas: nomCanevas(c.parent) }),
    ici: id === ou.canevas,
    agir: () => aller.canevas(id),
  }));
  const signets = lister(st).map(([id, s]): Entree => ({
    cle: cleLieu(projet, "signet", id),
    nom: s.nom || tr("Sans nom"),
    icone: "signet",
    detail: tr("Signet dans {canevas}", { canevas: nomCanevas(s.canevas) }),
    agir: () => aller.signet(id),
  }));
  const cartes = Object.entries(st.elements)
    .filter(([, e]) => e.kind !== "portal" && premiereLigne(e.text))
    .map(([id, e]): Entree => ({
      cle: cleLieu(projet, "carte", id),
      nom: premiereLigne(e.text).slice(0, NOM_MAX),
      icone: iconeDe(e),
      detail: estCadre(e) ? tr("Cadre dans {canevas}", { canevas: nomCanevas(e.canvas) }) : nomCanevas(e.canvas),
      agir: () => aller.carte(id),
    }));
  const documents = Object.entries(st.documents).map(([id, d]): Entree => ({
    cle: cleLieu(projet, "document", id),
    nom: d.title || tr("Sans titre"),
    icone: "journal",
    detail: st.sections[d.section]?.name || tr("Document"),
    ici: id === ou.doc,
    agir: () => aller.document(id),
  }));
  return [...canevas, ...signets, ...cartes, ...documents];
}

/** Les rubriques et les réglages d'une fenêtre de réglages, chacun ouvert à sa place. */
export function entreesReglages(sorte: string, fenetre: string, rubriques: Rubrique[], ouvrir: (nom: string) => void): Entree[] {
  return rubriques.flatMap((r): Entree[] => [
    { cle: `${sorte}:${r.id}`, nom: tr("{fenetre} : {rubrique}", { fenetre, rubrique: r.nom }), icone: r.icone, agir: () => ouvrir(r.nom) },
    ...r.reglages
      // Un réglage du nom de sa rubrique : la même ligne deux fois.
      .filter((x) => x.nom !== r.nom)
      .map((x) => ({ cle: `${sorte}:${r.id}/${x.nom}`, nom: x.nom, icone: r.icone, detail: `${fenetre} · ${r.nom}`, mots: x.mots, agir: () => ouvrir(x.nom) })),
  ]);
}

// ---- Au clavier ----------------------------------------------------------------

/** La ligne où mène une touche, en boucle ; `null` : pas la sienne. */
export function ligneVers(i: number, touche: string, n: number): number | null {
  if (n === 0) return null;
  const vers: Record<string, number> = {
    ArrowDown: (i + 1) % n,
    ArrowUp: (i + n - 1) % n,
    PageDown: Math.min(i + 8, n - 1),
    PageUp: Math.max(i - 8, 0),
  };
  return vers[touche] ?? null;
}

/** Son raccourci (Ctrl+K d'origine) demande la palette, sauf si un éditeur ou
 * une carte l'a pris, ou s'il écrit un signe dans le champ en cours (`saisie`). */
export function veutPalette(e: Pression & { defaultPrevented: boolean }, regles: Regles | null, saisie: boolean): boolean {
  return actionDe(e, regles) === "palette" && !(saisie && ecritUnSigne(e));
}
