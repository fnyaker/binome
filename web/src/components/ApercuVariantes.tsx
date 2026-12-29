import { For, Show } from "solid-js";

import { api } from "../api";
import type { VersionMontree } from "../montrees";
import { tr } from "../langues/langue";

/** Deux ou trois façons de faire côte à côte (docs/apercu.md § 6) : l'humain
 * les essaie dans la page, puis en garde une. */
export default function ApercuVariantes(props: {
  projet: string;
  version: VersionMontree;
  /** La page montrée en ce moment. */
  regardee: string;
  onRegarder: (id: string) => void;
  onGarder: (id: string) => void;
}) {
  return (
    <ul class="apercu-variantes" role="list" aria-label={tr("Variantes")}>
      <For each={props.version.variantes}>
        {(x) => (
          <li>
            <button
              class="apercu-vignette"
              aria-label={tr("Essayer {nom}", { nom: x.nom })}
              title={tr("L'essayer dans la page")}
              aria-pressed={props.regardee === x.chemin ? "true" : "false"}
              onClick={() => props.onRegarder(x.id)}
            >
              <Show when={x.image} fallback={<span class="small">{tr("Essayer")}</span>}>
                <img src={api.apercus.image(props.projet, x.id)} alt="" />
              </Show>
            </button>
            <strong class="small">{x.nom}</strong>
            <button class="small" aria-label={tr("Garder {nom}", { nom: x.nom })} onClick={() => props.onGarder(x.id)}>{tr("Garder")}</button>
          </li>
        )}
      </For>
    </ul>
  );
}
