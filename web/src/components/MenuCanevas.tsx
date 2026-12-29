// Le menu du clic droit sur le canevas : les gestes de l'élément ou du fond,
// avec leur raccourci.

import { For, onCleanup, onMount } from "solid-js";
import { tr } from "../langues/langue";

export interface Geste {
  libelle: string;
  touches?: string;
  agir: () => void;
}

export default function MenuCanevas(props: { x: number; y: number; gestes: Geste[]; onClose: () => void }) {
  let menu!: HTMLUListElement;
  const avant = document.activeElement as HTMLElement | null;
  const boutons = () => [...menu.querySelectorAll("button")];
  const dehors = (e: Event) => !menu.contains(e.target as Node) && props.onClose();
  onMount(() => {
    // Entier dans la fenêtre, même ouvert près d'un bord.
    const r = menu.getBoundingClientRect();
    menu.style.left = `${Math.max(8, Math.min(props.x, innerWidth - r.width - 8))}px`;
    menu.style.top = `${Math.max(8, Math.min(props.y, innerHeight - r.height - 8))}px`;
    boutons()[0]?.focus();
    window.addEventListener("pointerdown", dehors, true);
    window.addEventListener("wheel", dehors, true);
    window.addEventListener("blur", props.onClose);
  });
  onCleanup(() => {
    window.removeEventListener("pointerdown", dehors, true);
    window.removeEventListener("wheel", dehors, true);
    window.removeEventListener("blur", props.onClose);
  });
  const onKey = (e: KeyboardEvent) => {
    // Rien ne passe au canevas : Suppr ou Échap y feraient autre chose.
    e.stopPropagation();
    if (e.key === "Escape" || e.key === "Tab") {
      e.preventDefault();
      props.onClose();
      avant?.focus();
      return;
    }
    const pas = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (!pas) return;
    e.preventDefault();
    const l = boutons();
    l[(l.indexOf(document.activeElement as HTMLButtonElement) + pas + l.length) % l.length].focus();
  };
  return (
    <ul
      ref={menu}
      class="menu menu-canevas"
      role="menu"
      aria-label={tr("Gestes")}
      on:keydown={onKey}
      onContextMenu={(e) => e.preventDefault()}
    >
      <For each={props.gestes}>
        {(g) => (
          <li role="none">
            <button
              class="menu-ligne"
              role="menuitem"
              onClick={() => {
                props.onClose();
                g.agir();
              }}
            >
              {g.libelle}
              <span class="mono" aria-hidden="true">
                {g.touches}
              </span>
            </button>
          </li>
        )}
      </For>
    </ul>
  );
}
