import { Show, createSignal } from "solid-js";

import { SANS_NOM, actorColor, setLocalName } from "../api";
import type { ProjectSync } from "../sync";
import Icone from "./Icone";

/** Soi-même dans les présents : son nom se change là, sans quitter le projet
 * (docs/acces-distant.md, « À plusieurs »). */
export default function MonNom(props: { sync: ProjectSync }) {
  const [saisie, setSaisie] = createSignal<string | null>(null);
  const nom = () => props.sync.actor.name;
  /** D'autres sont là et ne sauraient pas qui parle. */
  const inconnu = () => nom() === SANS_NOM && Object.keys(props.sync.peers()).length > 0;
  const ouvrir = () => setSaisie(nom() === SANS_NOM ? "" : nom());
  const garder = (e: Event) => {
    e.preventDefault();
    setLocalName(saisie()!);
    setSaisie(null);
  };
  return (
    <li class="mon-nom">
      <span class="dot" style={{ background: actorColor(props.sync.actor.id) }} />
      <Show
        when={saisie() !== null}
        fallback={
          <>
            <span class="mon-nom-texte">{nom()} (toi)</span>
            <button class="icon" title="Changer ton nom" aria-label="Changer ton nom" onClick={ouvrir}>
              <Icone nom="crayon" taille={14} />
            </button>
            <Show when={inconnu()}>
              <button class="link mon-nom-aide" onClick={ouvrir}>
                Dis ton nom, pour que les autres te reconnaissent
              </button>
            </Show>
          </>
        }
      >
        <form onSubmit={garder}>
          <input
            ref={(el) => queueMicrotask(() => el.focus())}
            aria-label="Ton nom"
            maxLength={60}
            value={saisie()!}
            onInput={(e) => setSaisie(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key !== "Escape") return;
              e.stopPropagation();
              setSaisie(null);
            }}
          />
          <button type="submit" class="petit">
            Garder
          </button>
        </form>
      </Show>
    </li>
  );
}
