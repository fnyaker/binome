// Un cadre du canevas (docs/reperes.md § 3) : un titre et un fond qui groupent
// des éléments. Son fond laisse passer les gestes : on déplace la vue, on
// choisit et on pose une note dedans comme ailleurs. Seul son en-tête le tient.

import { For, Show, createEffect } from "solid-js";

import { actorColor } from "../api";
import { boiteDe, membres, plier } from "../cadres";
import { nommer } from "../cartes/liste";
import { glisser, tenir } from "../glisser";
import type { AgentNomme } from "../notifier";
import * as S from "../schema";
import type { ProjectSync } from "../sync";
import Icone from "./Icone";
import Marques from "./Marques";
import MenuBouton, { GesteMenu } from "./MenuBouton";
import type { Geste } from "./MenuCanevas";
import { fragments, tr, trn } from "../langues/langue";

/** La taille du titre, en unités du canevas : il se lit encore de loin, sans
 * dépasser son en-tête. */
const taille = (zoom: number) => Math.min(30, Math.max(15, 13 / zoom));

export default function Cadre(props: {
  sync: ProjectSync;
  id: string;
  zoom: number;
  rang: number;
  selected: boolean;
  saisi: boolean;
  deplacable: boolean;
  /** Ce qu'on tient y tomberait. */
  cible: boolean;
  remote?: { id: string; name: string };
  auTravail: AgentNomme[];
  autofocus: boolean;
  onSelect: (ajouter: boolean) => void;
  onSeul: () => void;
  onZoomer: () => void;
  groupe: () => string[];
  surCadres: (cadres: string[]) => void;
  gestes: () => Geste[];
}) {
  const { sync } = props;
  const el = () => sync.state.elements[props.id];
  /** Le nombre, puis le mot, qui se cache quand le cadre est étroit. */
  const compte = () => fragments(trn(membres(sync.state.elements, props.id).length, "{n}<mot> élément</mot>", "{n}<mot> éléments</mot>"));
  let titre!: HTMLInputElement;
  // Sans attendre l'image suivante : les premières lettres tapées iraient au canevas.
  createEffect(() => props.autofocus && titre.focus({ preventScroll: true }));
  const tirer = (e: PointerEvent & { currentTarget: HTMLElement }, mode: "move" | "resize") =>
    glisser(e, {
      choisir: props.onSelect,
      seul: props.onSeul,
      tenir: () => tenir(sync, mode === "move" ? props.groupe() : [props.id], mode, () => props.zoom, props.surCadres),
    });
  return (
    <Show when={el()}>
      <div
        class="cadre"
        data-id={props.id}
        role="group"
        aria-label={nommer(sync.state.elements, props.id)}
        tabindex="-1"
        classList={{
          selected: props.selected,
          plie: !!el().plie,
          cible: props.cible,
          saisi: props.saisi,
          deplacable: props.deplacable,
        }}
        style={{
          transform: `translate(${el().x}px, ${el().y}px)`,
          width: `${el().w}px`,
          height: `${boiteDe(el()).h}px`,
          "--rang": props.rang,
          "--remote": props.remote ? actorColor(props.remote.id) : "transparent",
        }}
      >
        <Marques remote={props.remote} agents={props.auTravail} />
        <div
          class="handle"
          onPointerDown={(e) => {
            e.stopPropagation();
            // Un champ ou un bouton choisit aussi son cadre.
            if (e.pointerType !== "touch" && e.button === 0 && e.target !== e.currentTarget) props.onSelect(e.shiftKey);
            tirer(e, "move");
          }}
          onDblClick={(e) => {
            if ((e.target as Element).closest("input, button, .menu-volet")) return;
            props.onZoomer();
          }}
        >
          <button
            class="icon cadre-pli"
            aria-expanded={!el().plie}
            aria-label={el().plie ? tr("Déplier le cadre") : tr("Plier le cadre")}
            title={el().plie ? tr("Déplier") : tr("Plier")}
            onClick={() => sync.edit((d) => plier(d, props.id, !el().plie), el().plie ? tr("cadre déplié") : tr("cadre plié"))}
          >
            <Icone nom="chevron" taille={16} />
          </button>
          <input
            ref={titre}
            class="cadre-titre"
            aria-label={tr("Titre du cadre")}
            placeholder={tr("Sans titre")}
            title={el().text}
            style={{ "font-size": `${taille(props.zoom)}px` }}
            value={el().text}
            onInput={(e) => {
              const v = e.currentTarget.value;
              sync.edit((d) => S.childText(d, "elements", props.id, "text").update(v), undefined, props.id);
            }}
            onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
          />
          <span class="cadre-nombre mono" title={compte().map((f) => f.texte).join("")}>
            <For each={compte()}>{(f) => (f.balise ? <span>{f.texte}</span> : f.texte)}</For>
          </span>
          <span class="actions-carte">
            <MenuBouton icone="points" libelle={tr("Actions du cadre")} taille={16}>
              {(fermer) => <For each={props.gestes()}>{(g) => <GesteMenu nom={g.libelle} fermer={fermer} agir={g.agir} />}</For>}
            </MenuBouton>
          </span>
        </div>
        <Show when={!el().plie}>
          <div class="resize" onPointerDown={(e) => (e.stopPropagation(), tirer(e, "resize"))} />
        </Show>
      </div>
    </Show>
  );
}
