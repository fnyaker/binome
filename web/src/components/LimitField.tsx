import { Show } from "solid-js";

import { Limit } from "../api";
import { limitChoice, limitFrom } from "../securite";
import { Choix, Nombre } from "./Champs";
import type { Lien } from "./Ligne";
import { tr } from "../langues/langue";

/** Une limite de conteneur : automatique, aucune, ou une valeur (au moins `min`). */
export default function LimitField(
  props: Partial<Lien> & {
    label: string;
    value: Limit;
    min: number;
    /** Libellé du choix automatique. */
    auto: string;
    onChange: (l: Limit) => void;
  },
) {
  const choice = () => limitChoice(props.value);
  const number = () => (typeof props.value === "number" ? props.value : props.min);
  return (
    <>
      <Choix
        id={props.id}
        label={props.label}
        valeur={choice()}
        options={[
          { valeur: "auto", libelle: props.auto },
          { valeur: "none", libelle: tr("Aucune limite") },
          { valeur: "value", libelle: tr("Valeur") },
        ]}
        onChange={(v) => props.onChange(limitFrom(v as "auto" | "none" | "value", number(), props.min))}
      />
      <Show when={choice() === "value"}>
        <Nombre label={tr("{label} : valeur", { label: props.label })} min={props.min} valeur={number()} onChange={props.onChange} />
      </Show>
    </>
  );
}
