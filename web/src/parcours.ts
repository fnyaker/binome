// Le canevas au clavier (docs/reperes.md § 7) : Tab passe d'un élément à
// l'autre, Entrée y entre, Échap en ressort.

/** Un élément du canevas ou un cadre. */
export const ENVELOPPE = ".element, .cadre";
const FOCUSABLES =
  'button:not(:disabled), input:not(:disabled), textarea:not(:disabled), select:not(:disabled), a[href], iframe, [contenteditable="true"], [tabindex]:not([tabindex="-1"])';

/** Celui d'après dans l'ordre de lecture ; `null` au bout. Sans départ : le premier. */
export function suivant(ordre: string[], id: string | undefined, pas: 1 | -1): string | null {
  const i = id === undefined ? -1 : ordre.indexOf(id);
  if (i < 0) return (pas > 0 ? ordre[0] : ordre.at(-1)) ?? null;
  return ordre[i + pas] ?? null;
}

/** Ce qui prend le focus dans un élément. */
const dedans = (enveloppe: Element) =>
  [...enveloppe.querySelectorAll<HTMLElement>(FOCUSABLES)].filter((f) => f.tabIndex >= 0 && (f.checkVisibility?.() ?? true));

/** Entre dans un élément : son texte ou sa page d'abord, avant ses boutons. */
export function entrer(enveloppe: Element) {
  const l = dedans(enveloppe);
  const corps = l.find((f) => f.matches("textarea, iframe")) ?? l.find((f) => !f.closest(".handle, .observed-tags")) ?? l[0];
  corps?.focus({ preventScroll: true });
}

/** Le focus, dans un élément, est-il au bout de ce que Tab y parcourt ? */
export function auBout(enveloppe: Element, actif: Element, pas: 1 | -1): boolean {
  const l = dedans(enveloppe);
  return l.at(pas > 0 ? -1 : 0) === actif;
}

interface Hote {
  /** La vue du canevas, et les deux bornes qui l'encadrent dans la page. */
  vue: () => HTMLElement;
  bornes: () => HTMLElement[];
  /** Les éléments visibles, dans l'ordre de lecture. */
  ordre: () => string[];
  choisi: () => string | undefined;
  /** Le choisit et l'amène dans la vue. */
  choisir: (id: string) => void;
  /** Ouvre son sous-canevas, s'il en a un. */
  ouvrir: (id: string) => boolean;
}

export function creerParcours(h: Hote) {
  /** Le focus passe par une borne pour sortir : elle ne le renvoie pas dedans. */
  let sortie = false;
  const focaliser = (e: HTMLElement | null | undefined) => e?.focus({ preventScroll: true });
  const aller = (id: string) => {
    h.choisir(id);
    focaliser(h.vue().querySelector<HTMLElement>(`[data-id="${id}"]`));
  };
  return {
    /** Le focus arrive sur une borne : il va à l'élément choisi, sinon au bord. */
    arriver(pas: 1 | -1) {
      if (sortie) return void (sortie = false);
      const id = h.choisi() ?? suivant(h.ordre(), undefined, pas);
      if (id) aller(id);
    },
    tab(e: KeyboardEvent) {
      const actif = document.activeElement!;
      const enveloppe = actif.closest<HTMLElement>(ENVELOPPE);
      if (enveloppe ? !h.vue().contains(enveloppe) : actif !== document.body || document.querySelector('[role="dialog"]')) return;
      const pas = e.shiftKey ? -1 : 1;
      if (enveloppe && actif !== enveloppe) {
        // Dans un élément, Tab le parcourt ; au bout, il passe au suivant.
        if (enveloppe.querySelector(".menu-volet") || !auBout(enveloppe, actif, pas)) return;
        if (pas < 0) {
          e.preventDefault();
          return focaliser(enveloppe);
        }
      }
      const id = enveloppe?.dataset.id ?? h.choisi();
      if (!id) return;
      const suite = suivant(h.ordre(), id, pas);
      if (suite) {
        e.preventDefault();
        return aller(suite);
      }
      // Au bout, le navigateur continue de la borne vers le reste de la page.
      sortie = true;
      focaliser(h.bornes()[pas > 0 ? 1 : 0]);
    },
    /** Entrée, sur un élément : dedans, ou dans son sous-canevas. */
    entrer(): boolean {
      const actif = document.activeElement as HTMLElement | null;
      if (!actif?.matches(ENVELOPPE) || !h.vue().contains(actif)) return false;
      if (!h.ouvrir(actif.dataset.id!)) entrer(actif);
      return true;
    },
  };
}
