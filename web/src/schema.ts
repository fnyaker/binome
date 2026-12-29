// Schéma du document Loro d'un projet. Miroir de `crates/binome-core/src/schema.rs`
// et `ops.rs` : garder les mêmes noms de conteneurs et de clés.

import { LoroDoc, LoroMap, LoroText } from "loro-crdt";

import { avecContenu, estCadre, rejoindre } from "./cadres";
import type { FluxJSON } from "./flux/modele";
import { tr } from "./langues/langue";

export const ROOT_CANVAS = "root";

export interface SectionJSON { name: string; order: number }
export interface DocumentJSON { title: string; section: string; order: number; body: string }
export interface CanvasJSON {
  name: string;
  parent: string | null;
  /** Réseau des cartes du canevas (`ask`, `all`, `none`) ; absent : hérité. */
  cardNetwork?: string;
}
export interface ElementJSON {
  canvas: string;
  kind: "note" | "portal" | "carte" | "cadre" | string;
  x: number;
  y: number;
  w: number;
  h: number;
  text: string;
  /** Son rang quand des éléments se recouvrent : le plus grand est devant. */
  z?: number;
  target?: string;
  /** Le cadre où il est (docs/reperes.md § 3) ; ce qui compte : `cadreDe` (cadres.ts). */
  cadre?: string;
  /** Un cadre qui ne montre que son titre ; absent : déplié. */
  plie?: boolean;
  /** Une carte (docs/cartes.md) : son code, ses droits et son état. */
  html?: string;
  css?: string;
  js?: string;
  /** Son module Rust, si elle en a un (docs/rust.md). */
  rust?: string;
  /** Le programme de son back-end, si elle en a un (docs/back-end.md). */
  backend?: string;
  manifeste?: unknown;
  etat?: Record<string, unknown>;
  createur?: string;
  reseauAccorde?: string[];
  reseauRefuse?: string[];
  backendAccorde?: string[];
  backendRefuse?: string[];
  couleursPropres?: string[];
  /** Son modèle et ses paramètres (docs/modeles.md), écrits par le moteur. */
  modele?: LienModele;
  parametres?: Record<string, unknown>;
}

/** D'où vient une carte (`binome_core::modeles::Lien`). */
export interface LienModele {
  id: string;
  version: number;
  niveau: "livre" | "commun" | "projet" | "plugin";
  empreinte: string;
  /** Son code a changé depuis la copie. */
  modifiee?: boolean;
}

/** Un agent observe un élément ou un canevas (voir docs/notifier.md). */
export interface ObservationJSON {
  agent: string;
  agentName: string;
  element?: string;
  canvas?: string;
  action: "notifier" | "sous_agent" | string;
  instruction?: string;
  base?: string;
  delayMs?: number;
}

/** Une vue nommée d'un canevas, partagée par le projet (docs/reperes.md § 2). */
export interface SignetJSON {
  nom: string;
  canevas: string;
  x: number;
  y: number;
  w: number;
  h: number;
  ordre: number;
}

/** Une note de la mémoire. */
export interface SouvenirJSON {
  titre: string;
  texte: string;
  /** Le nom de qui l'a écrite en dernier. */
  auteur: string;
  /** RFC 3339. */
  quand: string;
  /** Épinglée par l'humain : un agent n'y touche pas. */
  epingle: boolean;
}

export interface ProjectJSON {
  meta: { name: string; schema: number };
  sections: Record<string, SectionJSON>;
  documents: Record<string, DocumentJSON>;
  canvases: Record<string, CanvasJSON>;
  elements: Record<string, ElementJSON>;
  /** Absent tant qu'aucun agent n'a observé quoi que ce soit. */
  observations?: Record<string, ObservationJSON>;
  /** Les flux de travail (docs/flux.md) ; absent tant qu'il n'y en a pas. */
  flux?: Record<string, FluxJSON>;
  /** La mémoire du projet (docs/connaissances.md § 4) ; absente tant qu'elle est vide. */
  memoire?: Record<string, SouvenirJSON>;
  /** Les modèles du projet ; absent tant qu'il n'y en a pas. */
  modeles?: Record<string, { version: number }>;
  /** Les vues nommées ; absentes tant qu'il n'y en a pas. */
  signets?: Record<string, SignetJSON>;
}

export function emptyProject(): ProjectJSON {
  return { meta: { name: "", schema: 1 }, sections: {}, documents: {}, canvases: {}, elements: {} };
}

export function newId(): string {
  return crypto.randomUUID().replace(/-/g, "").slice(0, 12);
}

const map = (doc: LoroDoc, name: string) => doc.getMap(name);

function child(doc: LoroDoc, root: string, id: string): LoroMap {
  const m = map(doc, root).get(id);
  if (!(m instanceof LoroMap)) throw new Error(`${root}/${id} introuvable`);
  return m;
}

export function childText(doc: LoroDoc, root: string, id: string, key: string): LoroText {
  const t = child(doc, root, id).get(key);
  if (!(t instanceof LoroText)) throw new Error(tr("{root}/{id}/{key} n'est pas un texte", { root, id, key }));
  return t;
}

// ---- Projet -------------------------------------------------------------

export function renameProject(doc: LoroDoc, name: string) {
  map(doc, "meta").set("name", name);
}

// ---- Sections et documents ---------------------------------------------

export function createSection(doc: LoroDoc, name: string, order: number): string {
  const id = newId();
  const s = map(doc, "sections").setContainer(id, new LoroMap());
  s.set("name", name);
  s.set("order", order);
  return id;
}

export function renameSection(doc: LoroDoc, id: string, name: string) {
  child(doc, "sections", id).set("name", name);
}

export function createDocument(doc: LoroDoc, section: string, title: string): string {
  const id = newId();
  const d = map(doc, "documents").setContainer(id, new LoroMap());
  d.set("title", title);
  d.set("section", section);
  d.set("order", Date.now());
  d.setContainer("body", new LoroText());
  return id;
}

export function setDocumentTitle(doc: LoroDoc, id: string, title: string) {
  child(doc, "documents", id).set("title", title);
}

export function deleteDocument(doc: LoroDoc, id: string) {
  map(doc, "documents").delete(id);
}

// ---- Canevas et éléments ------------------------------------------------

/** Un élément neuf ; il entre dans le cadre où il tombe. */
export function createElement(
  doc: LoroDoc,
  canvas: string,
  kind: string,
  x: number,
  y: number,
  w: number,
  h: number,
  text: string,
): string {
  const id = newId();
  const e = map(doc, "elements").setContainer(id, new LoroMap());
  e.set("canvas", canvas);
  e.set("kind", kind);
  e.set("x", x);
  e.set("y", y);
  e.set("w", w);
  e.set("h", h);
  const t = e.setContainer("text", new LoroText());
  t.insert(0, text);
  rejoindre(doc, [id]);
  return id;
}

export function createNote(doc: LoroDoc, canvas: string, x: number, y: number, text = ""): string {
  return createElement(doc, canvas, "note", x, y, 220, 140, text);
}

/** Taille par défaut d'une carte (comme `binome_core::cartes`). */
export const CARTE_LARGEUR = 360;
export const CARTE_HAUTEUR = 240;

/** Une carte vide : son code, un manifeste vide, un état vide. */
export function createCarte(doc: LoroDoc, canvas: string, x: number, y: number, titre = tr("Carte")): string {
  const id = createElement(doc, canvas, "carte", x, y, CARTE_LARGEUR, CARTE_HAUTEUR, titre);
  const e = child(doc, "elements", id);
  for (const champ of ["html", "css", "js"]) e.setContainer(champ, new LoroText());
  e.set("manifeste", {});
  e.setContainer("etat", new LoroMap());
  return id;
}

/** Écrit une clé de l'état d'une carte ; `null` la retire. */
export function ecrireEtatCarte(doc: LoroDoc, id: string, cle: string, valeur: unknown) {
  const e = child(doc, "elements", id);
  let etat = e.get("etat");
  if (!(etat instanceof LoroMap)) etat = e.setContainer("etat", new LoroMap());
  const m = etat as LoroMap;
  if (valeur === null || valeur === undefined) m.delete(cle);
  else m.set(cle, valeur as never);
}

/** Le fichier que montre une carte Fichier (docs/fichier.md) ; `titre` : `null`
 * garde celui qu'elle a. Une seule écriture : Ctrl+Z revient au fichier d'avant. */
export function choisirFichier(doc: LoroDoc, id: string, chemin: string, titre: string | null) {
  const e = child(doc, "elements", id);
  e.set("parametres", { ...(e.get("parametres") as object | undefined), chemin });
  if (titre !== null) childText(doc, "elements", id, "text").update(titre);
}

/** Remplace le code et le manifeste d'une carte (éditeur, retour à une version). */
export function appliquerCode(
  doc: LoroDoc,
  id: string,
  code: { html: string; css: string; js: string; rust?: string; backend?: string },
  manifeste: unknown,
) {
  const e = child(doc, "elements", id);
  // Une carte sans module Rust, ou sans back-end, n'a pas son texte.
  for (const champ of ["rust", "backend"] as const) {
    if (code[champ] && !e.get(champ)) e.setContainer(champ, new LoroText());
    if (e.get(champ)) childText(doc, "elements", id, champ).update(code[champ] ?? "");
  }
  for (const champ of ["html", "css", "js"] as const) childText(doc, "elements", id, champ).update(code[champ]);
  e.set("manifeste", manifeste as never);
}

/** Change les réglages d'une carte dont l'interface écrit le manifeste. */
export function remplacerManifeste(doc: LoroDoc, id: string, manifeste: unknown) {
  child(doc, "elements", id).set("manifeste", manifeste as never);
}

/** L'humain accorde à une carte les origines de son manifeste. */
export function accorderReseau(doc: LoroDoc, id: string, origines: string[]) {
  const e = child(doc, "elements", id);
  e.set("reseauAccorde", origines);
  e.delete("reseauRefuse");
}

/** Le réseau des cartes d'un canevas ; `null` : hérité du parent. */
export function setCardNetwork(doc: LoroDoc, canvas: string, mode: string | null) {
  const c = child(doc, "canvases", canvas);
  if (mode === null) c.delete("cardNetwork");
  else c.set("cardNetwork", mode);
}

/** Crée un sous-canevas et la tuile-portail qui y mène. */
export function createSubcanvas(doc: LoroDoc, parent: string, name: string, x: number, y: number) {
  const canvasId = newId();
  const c = map(doc, "canvases").setContainer(canvasId, new LoroMap());
  c.set("name", name);
  c.set("parent", parent);
  const portal = createElement(doc, parent, "portal", x, y, 220, 130, name);
  child(doc, "elements", portal).set("target", canvasId);
  return { canvasId, portal };
}

export function renameCanvas(doc: LoroDoc, id: string, name: string) {
  child(doc, "canvases", id).set("name", name);
}

export function moveElement(doc: LoroDoc, id: string, x: number, y: number) {
  const e = child(doc, "elements", id);
  e.set("x", Math.round(x));
  e.set("y", Math.round(y));
}

export function resizeElement(doc: LoroDoc, id: string, w: number, h: number) {
  const e = child(doc, "elements", id);
  e.set("w", Math.round(Math.max(120, w)));
  e.set("h", Math.round(Math.max(60, h)));
}

export function deleteElement(doc: LoroDoc, id: string) {
  map(doc, "elements").delete(id);
}

/** Met des éléments d'un canevas devant tous les autres, ou derrière ; ils
 * gardent leur ordre entre eux. Les cadres, fonds des autres, s'empilent entre eux. */
export function empiler(doc: LoroDoc, ids: string[], devant: boolean) {
  const elements = map(doc, "elements").toJSON() as Record<string, ElementJSON>;
  const rang = (id: string) => elements[id].z ?? 0;
  const canevas = elements[ids[0]]?.canvas;
  for (const cadres of [true, false]) {
    const meme = (id: string) => estCadre(elements[id]) === cadres;
    const autres = Object.keys(elements).filter((id) => elements[id].canvas === canevas && meme(id) && !ids.includes(id));
    const tries = ids.filter((id) => elements[id] && meme(id)).sort((a, b) => rang(a) - rang(b));
    const debut = devant ? Math.max(0, ...autres.map(rang)) + 1 : Math.min(0, ...autres.map(rang)) - tries.length;
    tries.forEach((id, i) => child(doc, "elements", id).set("z", debut + i));
  }
}

/** Un élément copié, avec le contenu de son sous-canevas. */
export interface Copie {
  /** L'id de l'original : ce qu'il y a dans un cadre s'y retrouve. */
  id?: string;
  element: ElementJSON;
  sous?: { nom: string; reseau?: string; contenu: Copie[] };
}

/** Copie ces éléments, tels qu'ils sont ; un cadre vient avec son contenu. */
export function copier(p: ProjectJSON, ids: string[]): Copie[] {
  return avecContenu(p.elements, ids)
    .filter((id) => p.elements[id])
    .map((id) => {
      const element = JSON.parse(JSON.stringify(p.elements[id])) as ElementJSON;
      const c = element.target && p.canvases[element.target];
      if (!c) return { id, element };
      const dedans = Object.keys(p.elements).filter((e) => p.elements[e].canvas === element.target);
      return { id, element, sous: { nom: c.name, reseau: c.cardNetwork, contenu: copier(p, dedans) } };
    });
}

/** Ce qu'une copie ne reprend pas : sa place dans l'arbre, et les accords
 * donnés à l'original (le réseau se redemande). */
const PROPRES = new Set(["canvas", "target", "cadre", "createur", "reseauAccorde", "reseauRefuse", "backendAccorde", "backendRefuse", "fichiersConfies"]);
const TEXTES = new Set(["text", "html", "css", "js", "rust", "backend"]);

/** Colle des copies sur un canevas, décalées de (dx, dy) ; rend leurs ids. Une
 * copie va dans la copie de son cadre, sinon dans celui où elle tombe. */
export function coller(doc: LoroDoc, canvas: string, copies: Copie[], dx = 0, dy = 0): string[] {
  const ids = ecrireCopies(doc, canvas, copies, dx, dy);
  rejoindre(
    doc,
    ids.filter((_, i) => rangDuCadre(copies, copies[i]) < 0),
  );
  return ids;
}

/** La copie du cadre où était celle-ci, copiée avec lui. */
const rangDuCadre = (copies: Copie[], { element }: Copie) =>
  copies.findIndex((c) => c.id !== undefined && c.id === element.cadre);

function ecrireCopies(doc: LoroDoc, canvas: string, copies: Copie[], dx: number, dy: number): string[] {
  const neufs = copies.map(() => newId());
  copies.forEach((copie, i) => {
    const { element, sous } = copie;
    const e = map(doc, "elements").setContainer(neufs[i], new LoroMap());
    e.set("canvas", canvas);
    for (const [cle, valeur] of Object.entries(element)) {
      if (PROPRES.has(cle)) continue;
      if (TEXTES.has(cle)) e.setContainer(cle, new LoroText()).insert(0, valeur as string);
      else if (cle === "etat") {
        const etat = e.setContainer(cle, new LoroMap());
        for (const [k, v] of Object.entries(valeur as object)) etat.set(k, v);
      } else e.set(cle, valeur as never);
    }
    e.set("x", element.x + dx);
    e.set("y", element.y + dy);
    const cadre = rangDuCadre(copies, copie);
    if (cadre >= 0) e.set("cadre", neufs[cadre]);
    if (sous) {
      const cible = newId();
      const c = map(doc, "canvases").setContainer(cible, new LoroMap());
      c.set("name", sous.nom);
      c.set("parent", canvas);
      // « toutes les cartes ont le réseau » est un accord : il se redonne.
      if (sous.reseau && sous.reseau !== "all") c.set("cardNetwork", sous.reseau);
      e.set("target", cible);
      ecrireCopies(doc, cible, sous.contenu, 0, 0);
    }
  });
  return neufs;
}

/** Supprime une section et les documents qu'elle contient. */
export function deleteSection(doc: LoroDoc, id: string) {
  const docs = map(doc, "documents");
  for (const [docId, d] of Object.entries(docs.toJSON() as Record<string, DocumentJSON>)) {
    if (d.section === id) docs.delete(docId);
  }
  map(doc, "sections").delete(id);
}

/** Supprime un sous-canevas, ses descendants, tous leurs éléments et les
 * portails qui y mènent. Le canevas principal ne se supprime pas. */
export function deleteCanvas(doc: LoroDoc, id: string) {
  if (id === ROOT_CANVAS) throw new Error(tr("le canevas principal ne se supprime pas"));
  const canvases = map(doc, "canvases");
  const all = canvases.toJSON() as Record<string, CanvasJSON>;
  // Un canevas disparaît si `id` figure parmi ses ancêtres (lui compris).
  const under = (cid: string) => {
    const seen = new Set<string>();
    for (let cur: string | null = cid; cur && !seen.has(cur); cur = all[cur]?.parent ?? null) {
      if (cur === id) return true;
      seen.add(cur);
    }
    return false;
  };
  const doomed = new Set(Object.keys(all).filter(under));
  const elements = map(doc, "elements");
  for (const [eid, e] of Object.entries(elements.toJSON() as Record<string, ElementJSON>)) {
    if (doomed.has(e.canvas) || (e.target && doomed.has(e.target))) elements.delete(eid);
  }
  for (const cid of doomed) canvases.delete(cid);
}

/** Supprime un élément ; pour un portail, tout le sous-canevas. */
export function removeElement(doc: LoroDoc, id: string) {
  const target = (child(doc, "elements", id).toJSON() as ElementJSON).target;
  if (target) deleteCanvas(doc, target);
  else deleteElement(doc, id);
}

/** L'humain retire une observation ; déjà retirée, il ne se passe rien. */
export function removeObservation(doc: LoroDoc, id: string) {
  map(doc, "observations").delete(id);
}

/** Écrit une note de la mémoire, neuve ou non ; oubliée entre-temps, elle revient. */
export function ecrireNote(doc: LoroDoc, id: string, note: SouvenirJSON) {
  const notes = map(doc, "memoire");
  const la = notes.get(id);
  const n = la instanceof LoroMap ? la : notes.setContainer(id, new LoroMap());
  for (const [cle, valeur] of Object.entries(note)) if (n.get(cle) !== valeur) n.set(cle, valeur);
}

export function oublierNote(doc: LoroDoc, id: string) {
  map(doc, "memoire").delete(id);
}

/** Les sous-canevas de `parent`, par nom : l'ordre du document, lui, change
 * d'un chargement à l'autre. */
export function sousCanevas(p: ProjectJSON, parent: string): [string, CanvasJSON][] {
  // Stryker disable next-line EqualityOperator: deux canevas n'ont jamais le même id.
  const parId = (a: string, b: string) => (a < b ? -1 : 1);
  return Object.entries(p.canvases)
    .filter(([, c]) => c.parent === parent)
    .sort(([a, x], [b, y]) => x.name.localeCompare(y.name, "fr", { numeric: true }) || parId(a, b));
}

/** Combien d'éléments tient un canevas, sous-canevas compris. */
export const contenuDe = (p: ProjectJSON, canevas: string) =>
  Object.values(p.elements).filter((e) => canvasPath(p, e.canvas).includes(canevas)).length;

/** Chemin du canevas principal jusqu'à `id`. */
export function canvasPath(p: ProjectJSON, id: string): string[] {
  const path: string[] = [];
  let cur: string | null = id;
  const seen = new Set<string>();
  while (cur && p.canvases[cur] && !seen.has(cur)) {
    seen.add(cur);
    path.unshift(cur);
    cur = p.canvases[cur].parent;
  }
  return path;
}
