import { For, Show, createMemo, createSignal, onCleanup } from "solid-js";

import { localActor } from "../api";
import type { Essai } from "../essai";
import { ProjectSync } from "../sync";
import CarteVue from "./CarteVue";
import Icone from "./Icone";
import { iconeDe } from "../cartes/liste";
import "../canevas.css";

/** Les vraies cartes d'un projet, seules sur la page : ce qu'un agent essaie
 * avec essayer_carte. Le moteur attend `data-essai="pret"`. */
export default function VueEssai(props: { essai: Essai }) {
  const sync = new ProjectSync(props.essai.projet, localActor(), props.essai.billet);
  onCleanup(() => sync.close());
  const [chargees, setChargees] = createSignal<string[]>([]);
  const el = (id: string) => sync.state.elements[id];
  const pret = createMemo(() => sync.ready() && props.essai.cartes.every((id) => !el(id) || chargees().includes(id)));
  return (
    <main class="essai" classList={{ pleine: props.essai.pleine }} data-essai={pret() ? "pret" : "attente"}>
      <Show when={sync.ready()}>
        <For each={props.essai.cartes}>
          {(id) => (
            <Show when={el(id)}>
              <div
                class="element carte"
                data-id={id}
                style={props.essai.pleine ? undefined : { width: `${el(id).w}px`, height: `${el(id).h}px` }}
              >
                <CarteVue
                  sync={sync}
                  id={id}
                  modeles={[]}
                  onCode={() => {}}
                  onReglages={() => {}}
                  onPret={() => setChargees((l) => [...new Set([...l, id])])}
                  entete={() => (
                    <div class="handle">
                      <Icone nom={iconeDe(el(id))} taille={16} />
                      <span class="carte-titre">{el(id).text}</span>
                    </div>
                  )}
                />
              </div>
            </Show>
          )}
        </For>
      </Show>
    </main>
  );
}
