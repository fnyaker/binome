// Ce qui défile sous le pointeur garde son défilement (docs/canevas-et-sous-agents.md,
// « La vue »). Sert au canevas et, à part, à la page d'une carte (vite.config.ts).

/** Deux événements de molette plus proches font un même geste. */
export const SUITE_MS = 200;

/** Un élément, de `cible` à `limite` exclue, a-t-il encore à défiler dans le sens du geste ? */
export function peutDefiler(cible: Element | null, limite: Element | null, dx: number, dy: number): boolean {
  const vertical = Math.abs(dy) >= Math.abs(dx);
  for (let e = cible; e && e !== limite; e = e.parentElement) {
    const style = getComputedStyle(e);
    const overflow = (vertical ? style.overflowY : style.overflowX) || style.overflow;
    // La page défile sans le demander ; un champ de texte aussi.
    const libre = e === document.documentElement || e.tagName === "TEXTAREA";
    if (overflow !== "auto" && overflow !== "scroll" && !(libre && overflow !== "hidden" && overflow !== "clip")) continue;
    const [fait, vu, tout] = vertical
      ? [e.scrollTop, e.clientHeight, e.scrollHeight]
      : [e.scrollLeft, e.clientWidth, e.scrollWidth];
    const sens = vertical ? dy : dx;
    if (sens < 0 ? fait > 0 : sens > 0 && fait + vu < tout - 1) return true;
  }
  return false;
}
