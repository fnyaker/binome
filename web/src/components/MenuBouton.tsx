// Un bouton qui ouvre un petit volet accroché à lui : options, actions. Échap,
// un appui ailleurs ou un choix le ferment, et le focus revient au bouton.

import { type JSX, Show, createSignal, onCleanup, onMount } from "solid-js";

import { empiler } from "../fenetres";
import Icone, { type NomIcone } from "./Icone";

export default function MenuBouton(props: {
  icone?: NomIcone;
  libelle: string;
  taille?: number;
  /** À la place de l'icône : un nom, un compteur. */
  contenu?: JSX.Element;
  class?: string;
  /** Le contenu reçoit de quoi fermer le volet. */
  children: (fermer: () => void) => JSX.Element;
}) {
  const [ouvert, setOuvert] = createSignal(false);
  let racine!: HTMLDivElement;
  let bouton!: HTMLButtonElement;
  const fermer = () => {
    setOuvert(false);
    bouton.focus({ preventScroll: true });
  };
  const Volet = () => {
    let volet!: HTMLDivElement;
    const dehors = (e: Event) => {
      if (!(e.target instanceof Node && racine.contains(e.target))) setOuvert(false);
    };
    onMount(() => {
      const depiler = empiler(fermer);
      volet.focus({ preventScroll: true });
      window.addEventListener("pointerdown", dehors, true);
      // Un appui dans le cadre d'une carte ne se voit pas d'ici : la page perd le focus.
      window.addEventListener("blur", dehors);
      onCleanup(() => {
        depiler();
        window.removeEventListener("pointerdown", dehors, true);
        window.removeEventListener("blur", dehors);
      });
    });
    return (
      <div ref={volet} class="menu menu-volet" role="group" aria-label={props.libelle} tabindex="-1">
        {props.children(fermer)}
      </div>
    );
  };
  return (
    <div class={`menu-bouton ${props.class ?? ""}`} ref={racine}>
      <button
        ref={bouton}
        class={props.contenu ? undefined : "icon"}
        aria-label={props.libelle}
        title={props.libelle}
        aria-expanded={ouvert() ? "true" : "false"}
        onClick={() => setOuvert((o) => !o)}
      >
        <Show when={props.icone} fallback={props.contenu}>
          {(nom) => <Icone nom={nom()} taille={props.taille} />}
        </Show>
      </button>
      <Show when={ouvert()}>
        <Volet />
      </Show>
    </div>
  );
}

/** Une ligne d'un menu, en un mot. */
export function GesteMenu(props: { nom: string; danger?: boolean; fermer: () => void; agir: () => void }) {
  return (
    <button class="menu-ligne" classList={{ danger: props.danger }} onClick={() => (props.fermer(), props.agir())}>
      {props.nom}
    </button>
  );
}
