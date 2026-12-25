// Les fenêtres ouvertes, empilées : Échap ferme celle du dessus et elle seule
// (NAV-20), Tab reste dedans. Pas de <dialog> natif : il rendrait inerte
// l'arrêt d'urgence, qui doit répondre par-dessus tout (docs/securite.md).

const pile: { fermer: () => void }[] = [];

const surTouche = (e: KeyboardEvent) => {
  if (e.key !== "Escape" || e.defaultPrevented) return;
  e.preventDefault();
  pile.at(-1)!.fermer();
};

/** Pose une fenêtre sur la pile ; rend de quoi l'en retirer. */
export function empiler(fermer: () => void): () => void {
  const fenetre = { fermer };
  pile.push(fenetre);
  // Déjà posé par une autre fenêtre : le navigateur ne le double pas.
  window.addEventListener("keydown", surTouche);
  return () => {
    const i = pile.indexOf(fenetre);
    if (i < 0) return;
    pile.splice(i, 1);
    if (pile.length === 0) window.removeEventListener("keydown", surTouche);
  };
}

const ATTEIGNABLES = "a[href], button, input, select, textarea, summary, iframe, [tabindex]";

/** Garde Tab dans `cadre` : après le dernier élément vient le premier. */
export function boucler(cadre: HTMLElement, e: KeyboardEvent) {
  if (e.key !== "Tab") return;
  const suite = [...cadre.querySelectorAll<HTMLElement>(ATTEIGNABLES)].filter(
    (n) => n.tabIndex >= 0 && !n.matches(":disabled") && !n.closest("[hidden]"),
  );
  const actif = document.activeElement;
  const bout = e.shiftKey ? suite[0] : suite.at(-1);
  if (actif !== bout && actif !== cadre) return;
  // Depuis le cadre, le navigateur trouve seul le premier élément, s'il y en a un.
  if (bout && actif === cadre && !e.shiftKey) return;
  e.preventDefault();
  (e.shiftKey ? suite.at(-1) : suite[0])?.focus();
}
