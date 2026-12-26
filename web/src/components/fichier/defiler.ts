// Montrer un élément dans sa vue. `scrollIntoView` ferait aussi défiler ce qui
// l'entoure : le canevas glisserait sous la carte.

/** Ce qu'il faut défiler pour voir de `debut` à `fin` dans une vue de `taille`. */
const proche = (debut: number, fin: number, taille: number) =>
  debut < 0 ? debut : fin > taille ? Math.min(fin - taille, debut) : 0;

export function defilerVers(scene: HTMLElement, e: Element, ou: "debut" | "milieu" | "proche") {
  const [s, r] = [scene.getBoundingClientRect(), e.getBoundingClientRect()];
  // Le canevas peut être zoomé.
  const k = s.width / scene.offsetWidth || 1;
  const [haut, bas, vue] = [(r.top - s.top) / k, (r.bottom - s.top) / k, s.height / k];
  const y = ou === "debut" ? haut : ou === "milieu" ? (haut + bas - vue) / 2 : proche(haut, bas, vue);
  scene.scrollBy(proche((r.left - s.left) / k, (r.right - s.left) / k, s.width / k), y);
}
