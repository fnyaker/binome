// Les actions d'un élément du canevas, en boutons-icônes dans son en-tête. Ne
// montre que celles qu'on lui donne ; `repliees` les range dans un menu, pour un
// élément étroit.

import { type JSX, Show } from "solid-js";

import Icone, { type NomIcone } from "./Icone";
import MenuBouton from "./MenuBouton";
import { tr } from "../langues/langue";

export interface PropsActions {
  onReglages?: () => void;
  onCode?: () => void;
  onRecharger?: () => void;
  agrandie?: boolean;
  onAgrandir?: () => void;
  onPleinEcran?: () => void;
  onSupprimer?: () => void;
  repliees?: boolean;
  /** D'autres actions, avant celles-ci. */
  children?: JSX.Element;
}

export default function ActionsCarte(props: PropsActions) {
  const Actions = (p: { texte?: boolean; apres?: () => void }) => {
    const Action = (a: { nom: NomIcone; libelle: string; action?: () => void }) => (
      <Show when={a.action}>
        <button
          class={p.texte ? "menu-ligne" : "icon"}
          aria-label={a.libelle}
          title={p.texte ? undefined : a.libelle}
          onClick={() => {
            p.apres?.();
            a.action!();
          }}
        >
          <Icone nom={a.nom} taille={16} />
          <Show when={p.texte}>{a.libelle}</Show>
        </button>
      </Show>
    );
    return (
      <>
        <Action nom="reglages" libelle={tr("Réglages")} action={props.onReglages} />
        <Action nom="code" libelle={tr("Code")} action={props.onCode} />
        <Action nom="recharger" libelle={tr("Recharger")} action={props.onRecharger} />
        <Action
          nom={props.agrandie ? "reduire" : "agrandir"}
          libelle={props.agrandie ? tr("Réduire") : tr("Agrandir")}
          action={props.onAgrandir}
        />
        <Action nom="plein" libelle={tr("Plein écran")} action={props.onPleinEcran} />
        <Action nom="supprimer" libelle={tr("Supprimer")} action={props.onSupprimer} />
      </>
    );
  };
  return (
    <span class="actions-carte">
      {props.children}
      <Show when={props.repliees} fallback={<Actions />}>
        <MenuBouton icone="points" libelle={tr("Actions")} taille={16}>
          {(fermer) => <Actions texte apres={fermer} />}
        </MenuBouton>
      </Show>
    </span>
  );
}
