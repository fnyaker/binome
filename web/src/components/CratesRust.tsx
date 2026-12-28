import "../rust.css";

import { For, createResource } from "solid-js";

import { api } from "../api";
import { autresCrates, basculerCrate, nomCrate } from "../rust";
import { Motifs } from "./Champs";
import { tr } from "../langues/langue";

export const AIDE_CRATES =
  tr("Des bibliothèques de crates.io que le Rust des cartes et des flux peut prendre. Elles se téléchargent une fois, puis la compilation n'a plus de réseau.");

/** Les crates permises (docs/rust.md § 4) : celles que Binome connaît se
 * cochent, les autres s'écrivent. */
export default function CratesRust(props: { label: string; valeur: string[]; onChange: (crates: string[]) => void }) {
  const [connues] = createResource(() => api.carte.crates().catch(() => []));
  const cochee = (c: string) => props.valeur.some((v) => nomCrate(v) === nomCrate(c));
  const autres = () => autresCrates(props.valeur, connues() ?? []);
  return (
    <div class="crates-rust" role="group" aria-label={props.label}>
      <ul role="list">
        <For each={connues()}>
          {(c) => (
            <li>
              <label>
                <input type="checkbox" checked={cochee(c.crate)} onChange={() => props.onChange(basculerCrate(props.valeur, c.crate))} />
                <span class="mono">{nomCrate(c.crate)}</span>
                <span class="small muted">
                  {c.role} · {c.licence}
                </span>
              </label>
            </li>
          )}
        </For>
      </ul>
      <Motifs
        label={tr("{label} : autres, une par ligne", { label: props.label })}
        exemple={tr("rand@0.9")}
        valeur={autres()}
        onChange={(ecrites) => props.onChange([...props.valeur.filter((c) => !autres().includes(c)), ...ecrites])}
      />
    </div>
  );
}

/** Celles que prend un module, parmi les permises. */
export function CratesDuModule(props: { projet: string; choisies: string[]; onBasculer: (nom: string) => void }) {
  const [permises] = createResource(() => api.carte.cratesPermises(props.projet).catch(() => [] as string[]));
  // Une crate retirée des réglages reste là, pour la décocher.
  const noms = () => [...new Set([...(permises() ?? []).map(nomCrate), ...props.choisies])];
  return (
    <div class="crates-module small" role="group" aria-label={tr("Crates du module")}>
      <span class="muted">{noms().length > 0 ? tr("Crates :") : tr("Crates : aucune n'est permise. Réglages, rubrique Cartes, « Crates permises ».")}</span>
      <For each={noms()}>
        {(nom) => (
          <button type="button" class="puce" aria-pressed={props.choisies.includes(nom)} onClick={() => props.onBasculer(nom)}>
            {nom}
          </button>
        )}
      </For>
    </div>
  );
}
