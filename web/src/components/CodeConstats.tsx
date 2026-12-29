// Sous l'éditeur, ce que le serveur de langage trouve dans le fichier
// (docs/code.md § 6) : un bilan, et la liste qui mène à chaque ligne.

import { For, Show, createSignal, createUniqueId } from "solid-js";

import { type Constat, type RapportCode, bilanConstats } from "../constats";
import Icone from "./Icone";
import { tr } from "../langues/langue";

export default function CodeConstats(props: {
  rapport: RapportCode;
  /** Le texte n'est plus celui que le serveur a lu. */
  change: boolean;
  onAller: (c: Constat) => void;
  onReessayer: () => void;
}) {
  const [ouvert, setOuvert] = createSignal(false);
  const id = createUniqueId();
  const constats = () => props.rapport.constats;
  const mot = () => {
    const bilan = bilanConstats(constats());
    if (props.rapport.etat !== "analyse") return bilan;
    return constats().length > 0 ? tr("{bilan}, analyse en cours…", { bilan }) : tr("Analyse en cours…");
  };
  return (
    <section class="code-constats small" aria-label={tr("Diagnostics")}>
      <Show
        when={!props.rapport.raison}
        fallback={
          <p class="code-constats-tete">
            <span role="status">{props.rapport.raison}</span>
            <button class="court" onClick={props.onReessayer}>{tr("Réessayer")}</button>
          </p>
        }
      >
        <Show when={constats().length > 0} fallback={<p class="code-constats-tete" role="status">{mot()}</p>}>
          <button class="code-constats-tete" aria-expanded={ouvert()} aria-controls={id} onClick={() => setOuvert((o) => !o)}>
            <Icone nom="chevron" taille={14} />
            <span role="status">{mot()}</span>
            <Show when={props.change}>
              <span class="code-constats-note">{tr("avant tes changements")}</span>
            </Show>
          </button>
          <ul id={id} hidden={!ouvert()}>
            <For each={constats()}>
              {(c) => (
                <li>
                  <button onClick={() => props.onAller(c)}>
                    <span class={`code-constat de-${c.gravite}`}>{c.gravite}</span>
                    <span class="mono">{c.ligne}</span>
                    <span>{c.texte}</span>
                  </button>
                </li>
              )}
            </For>
          </ul>
        </Show>
      </Show>
    </section>
  );
}
