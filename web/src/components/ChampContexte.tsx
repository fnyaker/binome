import { Show, createSignal } from "solid-js";

import { lireNombre } from "../contexte";
import type { Lien } from "./Ligne";
import { tr } from "../langues/langue";

const BORNES = {
  contextMax: { min: 1000, max: 100_000_000, refus: tr("Au moins 1 000 jetons.") },
  compactAt: { min: 0, max: 100, refus: tr("De 10 à 100, ou 0 : jamais.") },
};

/** Champ d'un réglage de contexte (`contextMax` en jetons, `compactAt` en %) :
 * vide, il hérite ; une valeur hors bornes est refusée, le champ le dit et
 * revient à la valeur enregistrée. */
export default function ChampContexte(props: Partial<Lien> & {
  label: string;
  cle: "contextMax" | "compactAt";
  value: number | null | undefined;
  /** La valeur héritée, en mots. */
  placeholder: string;
  onChange: (v: number | null) => void;
}) {
  const [refus, setRefus] = createSignal(false);
  return (
    <div class="champ-contexte">
      <input
        type="number"
        id={props.id}
        aria-describedby={props["aria-describedby"]}
        step="1"
        min={BORNES[props.cle].min}
        max={BORNES[props.cle].max}
        aria-label={props.label}
        aria-invalid={refus()}
        placeholder={props.placeholder}
        value={props.value ?? ""}
        onChange={(e) => {
          const v = lireNombre(e.currentTarget.value, props.cle);
          setRefus(v === undefined);
          if (v === undefined) e.currentTarget.value = String(props.value ?? "");
          else props.onChange(v);
        }}
      />
      <Show when={refus()}>
        <p class="error small" role="alert">
          {BORNES[props.cle].refus}
        </p>
      </Show>
    </div>
  );
}
