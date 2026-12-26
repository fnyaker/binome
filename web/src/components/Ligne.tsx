import { type JSX, Show, createUniqueId } from "solid-js";

import "../reglages.css";

/** Ce qu'un contrôle reçoit de sa ligne : son libellé et son aide. */
export interface Lien {
  id: string;
  "aria-describedby"?: string;
}

/** Des réglages d'un même sujet, sous un sous-titre. `nu` : sans cadre, quand
 * le contenu a les siens. */
export function Groupe(props: {
  titre?: string;
  /** Ce que cherche la recherche, quand le titre de la rubrique suffit. */
  cle?: string;
  /** Une phrase, seulement si elle évite une erreur. */
  aide?: JSX.Element;
  /** À droite du titre. */
  action?: JSX.Element;
  class?: string;
  nu?: boolean;
  children: JSX.Element;
}) {
  const id = createUniqueId();
  return (
    <div
      class={`groupe-reglages ${props.class ?? ""}`}
      role={props.titre ? "group" : undefined}
      aria-labelledby={props.titre ? id : undefined}
      data-groupe={props.cle ?? props.titre}
    >
      <Show when={props.titre || props.action}>
        <div class="groupe-tete">
          <Show when={props.titre} fallback={<p class="groupe-aide">{props.aide}</p>}>
            <h4 id={id}>{props.titre}</h4>
          </Show>
          {props.action}
        </div>
      </Show>
      <Show when={props.aide && (props.titre || !props.action)}>
        <p class="groupe-aide">{props.aide}</p>
      </Show>
      <div classList={{ "groupe-lignes": !props.nu, "groupe-nu": props.nu }}>{props.children}</div>
    </div>
  );
}

/** La ligne d'un réglage, la seule forme : libellé (et une courte aide) à
 * gauche, contrôle à droite ; `large` : le contrôle dessous, sur toute la
 * largeur. `etat` : d'où vient la valeur, dans les réglages du projet. */
export default function Ligne(props: {
  nom: string;
  /** Ce que cherche la recherche, si ce n'est pas `nom`. */
  cle?: string;
  aide?: JSX.Element;
  large?: boolean;
  /** Le contenu a ses propres étiquettes (des cases, un bouton). */
  sansChamp?: boolean;
  etat?: JSX.Element;
  /** Pourquoi la dernière valeur a été refusée. */
  refus?: string | null;
  /** Des attributs `data-…` de la ligne. */
  donnees?: Record<`data-${string}`, string | boolean>;
  children: (l: Lien) => JSX.Element;
}) {
  const id = createUniqueId();
  const lien = (): Lien => ({ id, "aria-describedby": props.aide ? `${id}-aide` : undefined });
  return (
    <div class="ligne-reglage" classList={{ large: props.large, "avec-etat": !!props.etat }} data-reglage={props.cle ?? props.nom} {...props.donnees}>
      <div class="ligne-texte">
        <Show when={!props.sansChamp} fallback={<span class="ligne-nom">{props.nom}</span>}>
          <label class="ligne-nom" for={id}>
            {props.nom}
          </label>
        </Show>
        <Show when={props.aide}>
          <p id={`${id}-aide`} class="ligne-aide">
            {props.aide}
          </p>
        </Show>
      </div>
      <div class="ligne-controle">{props.children(lien())}</div>
      <Show when={props.etat}>
        <div class="ligne-etat">{props.etat}</div>
      </Show>
      <Show when={props.refus}>
        <p class="ligne-refus error small" role="alert">
          {props.refus}
        </p>
      </Show>
    </div>
  );
}

/** Un champ d'une fiche : son étiquette au-dessus. */
export function Champ(props: { nom: string; class?: string; children: (l: Lien) => JSX.Element }) {
  const id = createUniqueId();
  return (
    <div class={`champ-fiche ${props.class ?? ""}`}>
      <label for={id}>{props.nom}</label>
      {props.children({ id })}
    </div>
  );
}
