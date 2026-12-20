import { Show } from "solid-js";

import { JETONS, noteAccent } from "../theme/accent";
import { corrigerAccent, estAccent } from "../theme/jetons";

/** Choix d'un accent : aucun (hérité, ou le citron vert du thème) ou une
 * couleur propre, dont l'encre corrigée est signalée (COL-04). */
export default function AccentField(props: {
  label: string;
  /** Libellé du choix « aucun accent propre ». */
  inherit: string;
  value: string | null | undefined;
  onChange: (accent: string | null) => void;
}) {
  const propre = () => estAccent(props.value);
  const note = () => (propre() ? noteAccent(corrigerAccent(props.value!, JETONS)) : null);
  return (
    <div class="accent-field">
      <label class="field">
        {props.label}
        <span class="accent-controls">
          <select
            aria-label={props.label}
            value={propre() ? "propre" : ""}
            onChange={(e) => props.onChange(e.currentTarget.value ? JETONS.get("encre-accent")! : null)}
          >
            <option value="">{props.inherit}</option>
            <option value="propre">Couleur propre</option>
          </select>
          <Show when={propre()}>
            <input
              type="color"
              aria-label={`Couleur de l'accent (${props.label.toLowerCase()})`}
              value={props.value!}
              onChange={(e) => props.onChange(e.currentTarget.value)}
            />
          </Show>
        </span>
      </label>
      <Show when={note()}>
        <p class="accent-note small mono" role="status">
          {note()}
        </p>
      </Show>
    </div>
  );
}
