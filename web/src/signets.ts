// Les signets (docs/reperes.md § 2) : des vues nommées, partagées par le
// projet. Table `signets` du document.

import { type LoroDoc, LoroMap } from "loro-crdt";

import type { Boite, Camera } from "./gestes";
import { type ProjectJSON, type SignetJSON, newId } from "./schema";

const table = (doc: LoroDoc) => doc.getMap("signets");

/** Garde une vue ; elle se range après les autres. */
export function garder(doc: LoroDoc, nom: string, canevas: string, b: Boite): string {
  const id = newId();
  const dernier = Math.max(0, ...Object.values(table(doc).toJSON() as Record<string, SignetJSON>).map((s) => s.ordre));
  const s = table(doc).setContainer(id, new LoroMap());
  const entiers = { x: b.x, y: b.y, w: b.w, h: b.h, ordre: dernier + 1 };
  s.set("nom", nom.trim());
  s.set("canevas", canevas);
  for (const [cle, v] of Object.entries(entiers)) s.set(cle, Math.round(v));
  return id;
}

/** Effacé entre-temps par un autre, il ne revient pas. */
export function renommer(doc: LoroDoc, id: string, nom: string) {
  const s = table(doc).get(id);
  if (s instanceof LoroMap) s.set("nom", nom.trim());
}

export const effacer = (doc: LoroDoc, id: string) => table(doc).delete(id);

/** Les signets dont le canevas existe encore, dans leur ordre. */
export const lister = (p: Pick<ProjectJSON, "signets" | "canvases">): [string, SignetJSON][] =>
  Object.entries(p.signets ?? {})
    .filter(([, s]) => p.canvases[s.canevas] && s.w > 0 && s.h > 0)
    .sort(([a, s], [b, t]) => s.ordre - t.ordre || a.localeCompare(b));

const [ZOOM_MIN, ZOOM_MAX] = [0.1, 3];

/** La caméra qui montre cette vue en entier, au plus près. */
export function retrouver(b: Boite, largeur: number, hauteur: number): Camera {
  const z = Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, Math.min(largeur / b.w, hauteur / b.h)));
  return { z, x: (largeur - b.w * z) / 2 - b.x * z, y: (hauteur - b.h * z) / 2 - b.y * z };
}
