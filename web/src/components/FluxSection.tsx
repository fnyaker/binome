import { For } from "solid-js";

import type { Settings } from "../api";
import { BORNES_FLUX, type ReglageFlux } from "../flux/modele";
import { REGLAGES } from "../heritage";
import { Nombre } from "./Champs";
import Ligne, { Groupe } from "./Ligne";

const CHAMPS = Object.keys(BORNES_FLUX) as ReglageFlux[];

/** Rubrique « Flux » des réglages de l'application (voir docs/flux.md). */
export default function FluxSection(props: { settings: Settings; save: (s: Settings) => Promise<void> }) {
  return (
    <section class="flux-reglages">
      <Groupe>
        <For each={CHAMPS}>
          {(cle) => (
            <Ligne nom={REGLAGES.find((r) => r.cle === cle)!.libelle}>
              {(l) => (
                <Nombre
                  {...l}
                  min={BORNES_FLUX[cle][0]}
                  max={BORNES_FLUX[cle][1]}
                  valeur={props.settings[cle]}
                  onChange={(v) => props.save({ ...props.settings, [cle]: v })}
                />
              )}
            </Ligne>
          )}
        </For>
      </Groupe>
    </section>
  );
}
