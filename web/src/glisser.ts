// Déplacer et redimensionner les éléments du canevas, à la souris ou au doigt.
// Un cadre emporte son contenu ; ce qu'on lâche dans un cadre y entre.

import { avecContenu, cadreDe, libres, rejoindre, sous } from "./cadres";
import type { Point } from "./gestes";
import { moveElement, resizeElement } from "./schema";
import type { ProjectSync } from "./sync";
import { tr } from "./langues/langue";

export type Mode = "move" | "resize";

/** Suit le chemin du pointeur, en pixels : une écriture par image au plus, une
 * seule étape à annuler. `surCadres` : les cadres où tout tomberait maintenant. */
export function tenir(
  sync: Pick<ProjectSync, "state" | "edit" | "undo">,
  ids: string[],
  mode: Mode,
  zoom: () => number,
  surCadres: (cadres: string[]) => void = () => {},
) {
  const elements = sync.state.elements;
  const tous = mode === "move" ? avecContenu(elements, ids) : ids;
  const departs = tous.map((id) => ({ id, ...elements[id] }));
  // Ceux que leur cadre n'emporte pas : où ils tombent compte.
  const seuls = () => (mode === "move" ? libres(elements, tous) : []);
  let frame = 0;
  let next: Point | null = null;
  const ecrire = () => {
    frame = 0;
    const p = next!;
    sync.edit(
      (d) => {
        for (const e of departs) {
          // Supprimé entre-temps par un autre : on n'y touche plus.
          if (!elements[e.id]) continue;
          if (mode === "move") moveElement(d, e.id, e.x + p.x, e.y + p.y);
          else resizeElement(d, e.id, e.w + p.x, e.h + p.y);
        }
      },
      mode === "move" ? tr("déplacement") : tr("redimensionnement"),
    );
    surCadres([...new Set(seuls().map((id) => sous(elements, id)))].filter((c) => c !== null));
  };
  return {
    bouger(dx: number, dy: number) {
      if (!next) sync.undo.grouper();
      next = { x: dx / zoom(), y: dy / zoom() };
      frame ||= requestAnimationFrame(ecrire);
    },
    finir() {
      if (!next) return;
      // Le dernier mouvement compte, même si son image n'est pas venue.
      if (frame) {
        cancelAnimationFrame(frame);
        ecrire();
      }
      surCadres([]);
      if (seuls().some((id) => sous(elements, id) !== cadreDe(elements, id))) sync.edit((d) => rejoindre(d, tous), tr("déplacement"));
      sync.undo.degrouper();
    },
  };
}

/** En deçà, une main tremble en cliquant : rien ne bouge. */
const SEUIL_PX = 3;

/** Commence un geste de la souris sur l'en-tête ou le coin d'un élément. */
export function glisser(
  e: PointerEvent & { currentTarget: HTMLElement },
  o: {
    /** Le choisir ; `ajouter` (Maj) : avec les autres, ou plus. */
    choisir: (ajouter: boolean) => void;
    /** Le choisir, lui seul. */
    seul: () => void;
    tenir: () => ReturnType<typeof tenir>;
  },
) {
  // Au doigt, c'est le canevas qui décide.
  if (e.button !== 0 || e.pointerType === "touch") return;
  // Le titre et les actions de l'en-tête gardent leurs clics.
  if ((e.target as Element).closest("input, button, .menu-volet")) return;
  e.preventDefault();
  e.stopPropagation();
  // Le champ ou la carte qui avait le focus le garderait, et avec lui les touches.
  (document.activeElement as HTMLElement | null)?.blur();
  o.choisir(e.shiftKey);
  if (e.shiftKey) return;
  const start = { x: e.clientX, y: e.clientY };
  const prise = o.tenir();
  let bouge = false;
  const cible = e.currentTarget;
  cible.setPointerCapture(e.pointerId);
  const move = (ev: PointerEvent) => {
    const [dx, dy] = [ev.clientX - start.x, ev.clientY - start.y];
    if (!bouge && Math.hypot(dx, dy) < SEUIL_PX) return;
    bouge = true;
    prise.bouger(dx, dy);
  };
  const up = () => {
    for (const nom of ["pointerup", "pointercancel"] as const) cible.removeEventListener(nom, up);
    cible.removeEventListener("pointermove", move);
    prise.finir();
    // Un simple clic dans un groupe ne garde que lui.
    if (!bouge) o.seul();
  };
  cible.addEventListener("pointermove", move);
  for (const nom of ["pointerup", "pointercancel"] as const) cible.addEventListener(nom, up);
}
