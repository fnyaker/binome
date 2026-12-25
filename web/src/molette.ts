// La molette et le touchpad sur le canevas (docs/canevas-et-sous-agents.md,
// « La vue ») : deux doigts déplacent, pincer zoome, un cran de souris zoome.
// Le navigateur ne dit pas d'où vient un événement de molette : on le devine au
// début de chaque geste, et l'appareil peut trancher (appareil.ts).

import type { ModeMolette } from "./appareil";
import { SUITE_MS } from "./defiler";
import type { Point } from "./gestes";

/** Ce qu'on lit d'un `WheelEvent`. */
export interface Molette {
  deltaMode: number;
  deltaX: number;
  deltaY: number;
  /** Chrome et Safari : ±120 par cran de souris. */
  wheelDeltaY?: number;
  ctrlKey: boolean;
  metaKey: boolean;
}

export type Geste =
  | { sorte: "zoom"; facteur: number }
  | { sorte: "vue"; dx: number; dy: number }
  /** Laisser défiler ce qui est sous le pointeur. */
  | { sorte: "champ" }
  /** Ce qui défilait est au bout : le reste du geste ne fait rien. */
  | { sorte: "rien" };

/** Les pixels d'une ligne et d'une page. */
const PIXELS = [1, 16, 400];
/** Au plus ce que compte un pincement : un cran de souris avec Ctrl ne saute pas. */
const PINCE_MAX = 25;

/** Un cran de molette de souris, plutôt qu'un glissement sur un touchpad. */
export function estCran(e: Molette): boolean {
  if (e.deltaMode !== 0) return true;
  if (e.deltaX !== 0) return false;
  const roue = Math.abs(e.wheelDeltaY ?? 0);
  return (roue > 0 && roue % 120 === 0) || (Number.isInteger(e.deltaY) && Math.abs(e.deltaY) >= 50);
}

/** Lit les événements un à un et retient le geste en cours. */
export function creerMolette(maintenant: () => number = () => performance.now()) {
  let fin = -Infinity;
  // Posés au premier événement, qui ouvre un geste.
  let cran: boolean;
  let champ: boolean;
  /** `surChamp` : ce qui est sous le pointeur a-t-il encore à défiler ? */
  return (e: Molette, mode: ModeMolette, surChamp: () => boolean): Geste => {
    const unite = PIXELS[e.deltaMode];
    const [dx, dy] = [e.deltaX * unite, e.deltaY * unite];
    if (e.ctrlKey || e.metaKey)
      return { sorte: "zoom", facteur: Math.exp(-Math.max(-PINCE_MAX, Math.min(PINCE_MAX, dy)) / 100) };
    const t = maintenant();
    if (t - fin >= SUITE_MS) {
      cran = estCran(e);
      champ = surChamp();
    } else cran &&= estCran(e);
    fin = t;
    if (mode === "souris" || (mode === "auto" && cran)) return { sorte: "zoom", facteur: Math.exp(-dy * 0.0015) };
    if (champ) return { sorte: surChamp() ? "champ" : "rien" };
    return { sorte: "vue", dx, dy };
  };
}

/** Le pointeur d'une carte (`m`, dans sa page de `largeur` pixels) dans la nôtre. */
export function depuisCadre(
  m: Point,
  cadre: { left: number; top: number; width: number; height: number },
  largeur: number,
) {
  const echelle = largeur > 0 ? cadre.width / largeur : 1;
  const borne = (v: number, max: number) => Math.max(0, Math.min(max, v));
  return {
    clientX: cadre.left + borne(m.x * echelle, cadre.width),
    clientY: cadre.top + borne(m.y * echelle, cadre.height),
  };
}
