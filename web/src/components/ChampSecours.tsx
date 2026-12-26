import { For, Index, Show } from "solid-js";

import type { Harness, Secours } from "../api";
import { ajouter, changerHarness, deplacer, enPlace, proposer, retirer } from "../secours";
import { optionOf } from "../settings";
import { Choix } from "./Champs";
import { OptionSelect } from "./HarnessSection";
import Icone from "./Icone";

export const AIDE_SECOURS =
  "Si le modèle d'un agent échoue ou atteint sa limite, le premier de la liste qui marche prend le relais, et l'agent le dit dans le fil.";

/** La liste ordonnée des modèles de secours (docs/pannes.md). */
export default function ChampSecours(props: {
  label: string;
  /** Les harness détectés et actifs. */
  harness: Harness[];
  valeur: Secours[];
  onChange: (liste: Secours[]) => void;
  /** Ce qu'est chaque ligne : « secours », sinon un autre mot. */
  mot?: string;
  max?: number;
  /** Le même modèle peut y être deux fois. */
  repeter?: boolean;
  /** Retirer autrement ; `null` : rien ne se retire. */
  onRetirer?: ((i: number) => void) | null;
}) {
  const mot = props.mot ?? "secours";
  const de = (id: string) => props.harness.find((h) => h.id === id);
  const suivant = () => {
    if (props.max && props.valeur.length >= props.max) return null;
    const neuf = proposer(
      props.valeur,
      props.harness.map((h) => ({ id: h.id, modeles: optionOf(h, "model")?.values.map((v) => v.value) ?? [] })),
    );
    return neuf ?? (props.repeter ? (props.valeur.at(-1) ?? null) : null);
  };
  return (
    <div class="secours" role="group" aria-label={props.label}>
      <Show when={props.valeur.length > 0} fallback={<p class="ligne-aide">Aucun : l'agent s'arrête et te prévient.</p>}>
        <ol class="liste-reglages">
          <Index each={props.valeur}>
            {(s, i) => {
              const rang = `${mot} ${i + 1}`;
              return (
                <li>
                  <span class="secours-champs">
                    <Choix
                      label={`Harness de ${rang}`}
                      valeur={s().harness}
                      options={props.harness.map((h) => ({ valeur: h.id, libelle: h.name }))}
                      onChange={(h) => props.onChange(changerHarness(props.valeur, i, h))}
                    />
                    <For each={["model", "thought_level"] as const}>
                      {(categorie) => {
                        const champ = categorie === "model" ? "model" : "effort";
                        return (
                          <OptionSelect
                            label={`${categorie === "model" ? "Modèle" : "Effort"} de ${rang}`}
                            harness={de(s().harness)}
                            categorie={categorie}
                            value={s()[champ] ?? null}
                            onChange={(v) => props.onChange(enPlace(props.valeur, i, { [champ]: v }))}
                          />
                        );
                      }}
                    </For>
                  </span>
                  <span class="secours-gestes">
                    <Show when={!props.mot}>
                      <button
                        class="icon"
                        title="Essayer plus tôt"
                        aria-label={`Essayer plus tôt : ${rang}`}
                        disabled={i === 0}
                        onClick={() => props.onChange(deplacer(props.valeur, i, -1))}
                      >
                        <Icone nom="monter" taille={16} />
                      </button>
                    </Show>
                    <button
                      class="icon"
                      title="Retirer"
                      aria-label={`Retirer : ${rang}`}
                      disabled={props.onRetirer === null}
                      onClick={() => (props.onRetirer ? props.onRetirer(i) : props.onChange(retirer(props.valeur, i)))}
                    >
                      <Icone nom="fermer" taille={16} />
                    </button>
                  </span>
                </li>
              );
            }}
          </Index>
        </ol>
      </Show>
      <button class="petit" disabled={!suivant()} onClick={() => props.onChange(ajouter(props.valeur, suivant()!))}>
        {props.mot ? `Ajouter un ${mot}` : "Ajouter un modèle de secours"}
      </button>
    </div>
  );
}
