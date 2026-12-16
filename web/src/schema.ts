// Schéma du document Loro d'un projet. Miroir de `crates/binome-core/src/schema.rs`
// et `ops.rs` : garder les mêmes noms de conteneurs et de clés.

import { LoroDoc, LoroMap, LoroText } from "loro-crdt";

export const ROOT_CANVAS = "root";

export interface SectionJSON { name: string; order: number }
export interface DocumentJSON { title: string; section: string; order: number; body: string }
export interface CanvasJSON { name: string; parent: string | null }
export interface ElementJSON {
  canvas: string;
  kind: "note" | "portal" | string;
  x: number;
  y: number;
  w: number;
  h: number;
  text: string;
  target?: string;
}

export interface ProjectJSON {
  meta: { name: string; schema: number };
  sections: Record<string, SectionJSON>;
  documents: Record<string, DocumentJSON>;
  canvases: Record<string, CanvasJSON>;
  elements: Record<string, ElementJSON>;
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
  if (!(t instanceof LoroText)) throw new Error(`${root}/${id}/${key} n'est pas un texte`);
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
  if (text) t.insert(0, text);
  return id;
}

export function createNote(doc: LoroDoc, canvas: string, x: number, y: number, text = ""): string {
  return createElement(doc, canvas, "note", x, y, 220, 140, text);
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
