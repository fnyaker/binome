// Les champs qu'un flux demande à l'humain : au lancement, ou en route.

import { For, Match, Switch } from "solid-js";

import type { Champ } from "../../flux/modele";
import { Champ as Etiquette } from "../Ligne";
import { tr } from "../../langues/langue";

export type Valeurs = Record<string, unknown>;

export default function Formulaire(props: { champs: Champ[]; valeurs: Valeurs; onChange: (nom: string, v: unknown) => void }) {
  const texte = (c: Champ) => String(props.valeurs[c.nom] ?? "");
  const aide = (c: Champ) => c.aide || (c.type === "liste" ? tr("Un élément par ligne") : c.type === "json" ? tr("Du JSON") : "");
  return (
    <For each={props.champs}>
      {(c) => (
        <Etiquette nom={`${c.nom.replace(/_/g, " ")}${c.facultatif ? " (facultatif)" : ""}`}>
          {(l) => (
            <Switch
              fallback={
                <input
                  {...l}
                  type={c.type === "nombre" ? "number" : "text"}
                  step="any"
                  placeholder={aide(c)}
                  value={texte(c)}
                  onInput={(e) => props.onChange(c.nom, e.currentTarget.value)}
                />
              }
            >
              <Match when={c.type === "texte_long" || c.type === "liste" || c.type === "json"}>
                <textarea
                  {...l}
                  rows={3}
                  placeholder={aide(c)}
                  value={texte(c)}
                  onInput={(e) => props.onChange(c.nom, e.currentTarget.value)}
                />
              </Match>
              <Match when={c.type === "case"}>
                <span class="flux-case">
                  <input
                    {...l}
                    type="checkbox"
                    checked={props.valeurs[c.nom] === true}
                    onChange={(e) => props.onChange(c.nom, e.currentTarget.checked)}
                  />
                  <span class="muted small">{c.aide}</span>
                </span>
              </Match>
              <Match when={c.type === "choix"}>
                <select {...l} onChange={(e) => props.onChange(c.nom, e.currentTarget.value)}>
                  <option value="" selected={!texte(c)}>
                    {c.aide || tr("Choisis")}
                  </option>
                  <For each={c.choix ?? []}>
                    {(o) => (
                      <option value={o} selected={o === texte(c)}>
                        {o}
                      </option>
                    )}
                  </For>
                </select>
              </Match>
            </Switch>
          )}
        </Etiquette>
      )}
    </For>
  );
}

/** Une case jamais touchée vaut « non », pas « rien ». */
export const completer = (champs: Champ[], v: Valeurs): Valeurs => ({
  ...Object.fromEntries(champs.filter((c) => c.type === "case").map((c) => [c.nom, false])),
  ...v,
});
