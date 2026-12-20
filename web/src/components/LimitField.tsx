import { Show } from "solid-js";

import { Limit } from "../api";
import { limitChoice, limitFrom } from "../securite";

/** Une limite de conteneur : automatique, aucune, ou une valeur (au moins `min`). */
export default function LimitField(props: {
  label: string;
  value: Limit;
  min: number;
  /** Libellé du choix automatique. */
  auto: string;
  onChange: (l: Limit) => void;
}) {
  const choice = () => limitChoice(props.value);
  const number = () => (typeof props.value === "number" ? props.value : props.min);
  return (
    <span class="limit-field">
      <select
        aria-label={props.label}
        value={choice()}
        onChange={(e) => props.onChange(limitFrom(e.currentTarget.value as "auto" | "none" | "value", number(), props.min))}
      >
        <option value="auto">{props.auto}</option>
        <option value="none">Aucune limite</option>
        <option value="value">Valeur…</option>
      </select>
      <Show when={choice() === "value"}>
        <input
          type="number"
          min={props.min}
          step="1"
          aria-label={`${props.label} : valeur`}
          value={number()}
          onChange={(e) => props.onChange(limitFrom("value", e.currentTarget.valueAsNumber, props.min))}
        />
      </Show>
    </span>
  );
}
