import "../rust.css";

import { For, Show, createSignal } from "solid-js";

import { api } from "../api";
import { type DiagnosticRust, type EtatRust, lieuRust } from "../rust";
import { tr } from "../langues/langue";

/** Où en est le module Rust d'une carte (docs/rust.md § 2) : ses erreurs, ce que
 * la carte montre en attendant, et de quoi compiler encore. */
export default function RustCarte(props: {
  class?: string;
  projet: string;
  carte: string;
  etat: EtatRust;
  onCode?: () => void;
  /** Mène à une erreur dans l'éditeur. */
  onAller?: (d: DiagnosticRust) => void;
}) {
  const [refus, setRefus] = createSignal<string | null>(null);
  const encore = () => {
    setRefus(null);
    api.carte.recompiler(props.projet, props.carte).catch((e: Error) => setRefus(e.message));
  };
  const erreurs = () => props.etat.erreurs ?? [];
  return (
    <div class={`rust-etat small ${props.class ?? ""}`}>
      <Show when={props.etat.phase !== "compile"} fallback={<p role="status">{tr("Le module Rust se compile. La première fois, préparer le conteneur prend quelques minutes.")}</p>}>
        <Show when={props.etat.raison}>
          <p>{props.etat.raison}</p>
        </Show>
        <Show when={erreurs().length > 0}>
          <ul role="list">
            <For each={erreurs()}>
              {(d) => (
                <li>
                  <Show when={props.onAller && d.ligne} fallback={<strong>{lieuRust(d)}</strong>}>
                    <button class="link" onClick={() => props.onAller!(d)}>
                      {lieuRust(d)}
                    </button>
                  </Show>
                  <span class="mono">{d.message}</span>
                  <Show when={d.aide}>
                    <span class="muted">{tr("Conseil : {aide}", { aide: d.aide })}</span>
                  </Show>
                </li>
              )}
            </For>
          </ul>
        </Show>
      </Show>
      <Show when={props.etat.ancien}>
        <p class="muted">{tr("En attendant, la carte garde le dernier module qui marchait.")}</p>
      </Show>
      <Show when={refus()}>
        <p class="error" role="alert">{refus()}</p>
      </Show>
      <Show when={props.etat.phase !== "compile"}>
        <div class="rust-gestes">
          <button class="small" onClick={encore}>{tr("Compiler encore")}</button>
          <Show when={props.onCode}>
            <button class="small ghost" onClick={props.onCode}>{tr("Ouvrir le code")}</button>
          </Show>
        </div>
      </Show>
    </div>
  );
}
