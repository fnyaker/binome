import { JSX, Show, onCleanup, onMount } from "solid-js";

import { boucler, empiler } from "../fenetres";
import Icone from "./Icone";

/** Fenêtre modale : titre fixe, corps qui défile, pied éventuel. Échap ou un
 * clic hors du cadre la ferme ; le focus revient à ce qui l'a ouverte. */
export default function Modal(props: {
  title: string;
  onClose: () => void;
  wide?: boolean;
  /** Rubriques : hauteur fixe, le corps gère lui-même son défilement. */
  rubriques?: boolean;
  pied?: JSX.Element;
  children: JSX.Element;
}) {
  let cadre!: HTMLDivElement;
  const avant = document.activeElement as HTMLElement | null;
  onMount(() => {
    const depiler = empiler(() => props.onClose());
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
      onClick={(e) => appuiDehors && e.target === e.currentTarget && props.onClose()}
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
        <header>
          <h2>{props.title}</h2>
          <button class="icon" title="Fermer" onClick={props.onClose}>
            <Icone nom="fermer" />
          </button>
        </header>
        <div class="modal-corps">{props.children}</div>
        <Show when={props.pied}>
          <footer class="modal-pied">{props.pied}</footer>
        </Show>
      </div>
    </div>
  );
}
