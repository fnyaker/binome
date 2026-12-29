import { Show, createSignal } from "solid-js";

import { SANS_NOM, actorColor, setLocalName } from "../api";
import type { ProjectSync } from "../sync";
import Icone from "./Icone";
import { tr } from "../langues/langue";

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
            <span class="mon-nom-texte">{tr("{nom} (toi)", { nom: nom() })}</span>
            <button class="icon" title={tr("Changer ton nom")} aria-label={tr("Changer ton nom")} onClick={ouvrir}>
              <Icone nom="crayon" taille={14} />
            </button>
            <Show when={inconnu()}>
              <button class="link mon-nom-aide" onClick={ouvrir}>{tr("Dis ton nom aux autres")}</button>
            </Show>
          </>
        }
      >
        <form onSubmit={garder}>
          <input
            ref={(el) => queueMicrotask(() => el.focus())}
            aria-label={tr("Ton nom")}
            maxLength={60}
            value={saisie()!}
            onInput={(e) => setSaisie(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key !== "Escape") return;
              e.stopPropagation();
              setSaisie(null);
            }}
          />
          <button type="submit" class="petit">{tr("Garder")}</button>
        </form>
      </Show>
    </li>
  );
}
