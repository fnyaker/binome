import { Show } from "solid-js";

import { JETONS, noteAccent } from "../theme/accent";
import { corrigerAccent, estAccent } from "../theme/jetons";
import { Choix } from "./Champs";
import Ligne from "./Ligne";
import { tr } from "../langues/langue";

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
    <Ligne
      nom={props.label}
      aide={
        <Show when={note()}>
          <span class="accent-note mono" role="status">
            {note()}
          </span>
        </Show>
      }
    >
      {(l) => (
        <>
          <Choix
            {...l}
            label={props.label}
            valeur={propre() ? "propre" : ""}
            options={[
              { valeur: "", libelle: props.inherit },
              { valeur: "propre", libelle: tr("Couleur propre") },
            ]}
            onChange={(v) => props.onChange(v ? JETONS.get("encre-accent")! : null)}
          />
          <Show when={propre()}>
            <input
              type="color"
              aria-label={tr("Couleur de l'accent ({label})", { label: props.label.toLowerCase() })}
              value={props.value!}
              onChange={(e) => props.onChange(e.currentTarget.value)}
            />
          </Show>
        </>
      )}
    </Ligne>
  );
}
