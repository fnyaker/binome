import { JSX, Show, onCleanup, onMount, untrack } from "solid-js";

import { etroite } from "../ecran";
import { boucler, empiler } from "../fenetres";
import { retours } from "../retours";
import Icone from "./Icone";
import { tr } from "../langues/langue";

/** Fenêtre modale : titre fixe, corps qui défile, pied éventuel. Échap ou un
 * clic hors du cadre la ferme ; le focus revient à ce qui l'a ouverte. Sur téléphone,
 * le bouton retour du navigateur la ferme aussi. */
export default function Modal(props: {
  title: string;
  onClose: () => void;
  wide?: boolean;
  /** Rubriques : hauteur fixe, le corps gère lui-même son défilement. */
  rubriques?: boolean;
  pied?: JSX.Element;
  /** À la place du titre et de sa croix : reçoit de quoi fermer. */
  tete?: (fermer: () => void) => JSX.Element;
  children: JSX.Element;
}) {
  let cadre!: HTMLDivElement;
  const retour = untrack(etroite) ? retours.ouvrir(() => props.onClose()) : null;
  onCleanup(() => retour?.retirer());
  const fermer = () => (retour ? retour.fermer() : props.onClose());
  const avant = document.activeElement as HTMLElement | null;
  onMount(() => {
    const depiler = empiler(fermer);
    // Un champ `autofocus` du contenu passe avant le cadre.
    const premier = cadre.querySelector<HTMLElement>("[autofocus]");
    (premier ?? cadre).focus({ preventScroll: true });
    onCleanup(() => {
      depiler();
      if (avant?.isConnected) avant.focus({ preventScroll: true });
    });
  });
  // Un texte sélectionné en débordant du cadre ne ferme pas la fenêtre.
  let appuiDehors = false;
  return (
    <div
      class="modal-backdrop"
      onPointerDown={(e) => (appuiDehors = e.target === e.currentTarget)}
      onClick={(e) => appuiDehors && e.target === e.currentTarget && fermer()}
    >
      <div
        ref={cadre}
        class="modal"
        classList={{ wide: props.wide, "a-rubriques": props.rubriques }}
        role="dialog"
        aria-modal="true"
        aria-label={props.title}
        tabindex="-1"
        onKeyDown={(e) => boucler(cadre, e)}
      >
        <Show when={!props.tete} fallback={props.tete!(fermer)}>
          <header>
            <h2>{props.title}</h2>
            <button class="icon" title={tr("Fermer")} onClick={fermer}>
              <Icone nom="fermer" />
            </button>
          </header>
        </Show>
        <div class="modal-corps">{props.children}</div>
        <Show when={props.pied}>
          <footer class="modal-pied">{props.pied}</footer>
        </Show>
      </div>
    </div>
  );
}
