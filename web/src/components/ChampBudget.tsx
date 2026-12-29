// Ce qu'un niveau peut dépenser (docs/couts.md) : trois plafonds, chacun
// facultatif, et la durée sur laquelle ils comptent.

import { For, Show, createEffect, createSignal, on } from "solid-js";

import { type Budget, type Periode, PERIODES, lireBudget } from "../equipe";
import { Choix } from "./Champs";
import { region, tr } from "../langues/langue";

export const AIDE_BUDGET = tr("Au plafond, l'agent finit son tour puis attend que tu dises de reprendre. Vide : sans limite.");

const PLAFONDS = [
  { cle: "cents", libelle: tr("Coût ($)") },
  { cle: "tokens", libelle: tr("Jetons") },
  { cle: "minutes", libelle: tr("Travail (min)") },
] as const;

export default function ChampBudget(props: {
  label: string;
  valeur: Budget;
  /** `undefined` : plus aucun plafond. */
  onChange: (b: Budget | undefined) => void;
}) {
  const [refus, setRefus] = createSignal(false);
  // Choisie avant le premier plafond, elle n'est encore enregistrée nulle part.
  const [periode, setPeriode] = createSignal<Periode>("month");
  createEffect(on(() => props.valeur.period, setPeriode));
  const montre = (cle: (typeof PLAFONDS)[number]["cle"]) => {
    const n = props.valeur[cle];
    return n === undefined ? "" : (cle === "cents" ? n / 100 : n).toLocaleString(region(), { useGrouping: false });
  };
  const vide = () => PLAFONDS.every((p) => props.valeur[p.cle] === undefined);
  return (
    <div class="champ-budget" role="group" aria-label={props.label}>
      <For each={PLAFONDS}>
        {(p) => (
          <label>
            <span class="small muted">{p.libelle}</span>
            <input
              inputmode="decimal"
              placeholder={tr("Sans limite")}
              value={montre(p.cle)}
              onChange={(e) => {
                const lu = lireBudget({ ...props.valeur, period: periode() }, p.cle, e.currentTarget.value);
                setRefus(lu === null);
                if (lu === null) e.currentTarget.value = montre(p.cle);
                else if (lu || !vide()) props.onChange(lu);
              }}
            />
          </label>
        )}
      </For>
      <label>
        <span class="small muted">{tr("Compté sur")}</span>
        <Choix
          valeur={periode()}
          options={PERIODES}
          onChange={(v) => {
            setPeriode(v as Periode);
            if (!vide()) props.onChange({ ...props.valeur, period: v as Periode });
          }}
        />
      </label>
      <Show when={refus()}>
        <p class="error small" role="alert">{tr("Un nombre plus grand que zéro, ou rien.")}</p>
      </Show>
    </div>
  );
}
