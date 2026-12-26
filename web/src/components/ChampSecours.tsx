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
}) {
  const de = (id: string) => props.harness.find((h) => h.id === id);
  const suivant = () =>
    proposer(
      props.valeur,
      props.harness.map((h) => ({ id: h.id, modeles: optionOf(h, "model")?.values.map((v) => v.value) ?? [] })),
    );
  return (
    <div class="secours" role="group" aria-label={props.label}>
      <Show when={props.valeur.length > 0} fallback={<p class="ligne-aide">Aucun : l'agent s'arrête et te prévient.</p>}>
        <ol class="liste-reglages">
          <Index each={props.valeur}>
            {(s, i) => {
              const rang = `secours ${i + 1}`;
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
                    <button
                      class="icon"
                      title="Essayer plus tôt"
                      aria-label={`Essayer plus tôt : ${rang}`}
                      disabled={i === 0}
                      onClick={() => props.onChange(deplacer(props.valeur, i, -1))}
                    >
                      <Icone nom="monter" taille={16} />
                    </button>
                    <button
                      class="icon"
                      title="Retirer"
                      aria-label={`Retirer : ${rang}`}
                      onClick={() => props.onChange(retirer(props.valeur, i))}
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
        Ajouter un modèle de secours
      </button>
    </div>
  );
}
