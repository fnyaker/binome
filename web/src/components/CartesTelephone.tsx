// Les cartes sur téléphone (docs/telephone.md) : le canevas en liste, puis un
// élément à la fois, en plein écran.

import { For, Show, createEffect, createMemo, createSignal } from "solid-js";

import { apercuDe } from "../apercu";
import { estNavigateur } from "../navigateur";
import { listeCartes, voisines } from "../cartes/liste";
import type { AgentNomme } from "../notifier";
import * as S from "../schema";
import type { ProjectSync } from "../sync";
import ApercuVue from "./ApercuVue";
import CarteVue from "./CarteVue";
import Chemin from "./Chemin";
import NavigateurVue from "./NavigateurVue";
import EditeurCarte from "./EditeurCarte";
import ReglagesCarte from "./ReglagesCarte";
import { creerListeModeles } from "./listeModeles";

export default function CartesTelephone(props: {
  sync: ProjectSync;
  canvasId: string;
  onNavigate: (id: string) => void;
  /** L'élément en plein écran, tenu par l'historique du navigateur (couche.ts). */
  ouverte: string | null;
  onOuvrir: (id: string) => void;
  onFermer: () => void;
  agents: AgentNomme[];
}) {
  const { sync } = props;
  const st = sync.state;
  const liste = createMemo(() => listeCartes(st.elements, props.canvasId));
  const place = () => (props.ouverte ? voisines(liste(), props.ouverte) : null);
  // La carte ouverte a disparu (supprimée ailleurs) : retour à la liste.
  createEffect(() => props.ouverte && !place() && props.onFermer());

  return (
    <Show
      when={place() && props.ouverte}
      keyed
      fallback={
        <main class="cartes-telephone" aria-label="Cartes du canevas">
          <Chemin sync={sync} canvasId={props.canvasId} onNavigate={props.onNavigate} />
          <ul class="liste-cartes" role="list">
            <For
              each={liste()}
              fallback={<li class="muted">Rien sur ce canevas. La vue Canevas permet d'y poser une note ou une carte.</li>}
            >
              {(c) => (
                <li>
                  <button onClick={() => (c.canevas ? props.onNavigate(c.canevas) : props.onOuvrir(c.id))}>
                    <span class="liste-titre">{c.titre}</span>
                    <span class="etiquette">{c.type}</span>
                    <span aria-hidden="true">›</span>
                  </button>
                </li>
              )}
            </For>
          </ul>
        </main>
      }
    >
      {(id) => (
        <main class="carte-ouverte" aria-label="Carte ouverte">
          <Contenu sync={sync} id={id} agents={props.agents} />
          <nav class="barre-carte" aria-label="Cartes">
            <button aria-label="Retour à la liste" onClick={props.onFermer}>
              Retour
            </button>
            <button aria-label="Carte précédente" disabled={!place()?.precedente} onClick={() => props.onOuvrir(place()!.precedente!)}>
              ←
            </button>
            <span class="carte-rang mono">
              {place()?.rang} / {place()?.total}
            </span>
            <button aria-label="Carte suivante" disabled={!place()?.suivante} onClick={() => props.onOuvrir(place()!.suivante!)}>
              →
            </button>
          </nav>
        </main>
      )}
    </Show>
  );
}

function Contenu(props: { sync: ProjectSync; id: string; agents: AgentNomme[] }) {
  const { sync } = props;
  const el = () => sync.state.elements[props.id];
  const [modeles, relireModeles] = creerListeModeles(sync);
  const [fenetre, setFenetre] = createSignal<"code" | "reglages" | null>(null);
  const reglages = () => setFenetre("reglages");
  const fermer = () => setFenetre(null);
  const ecrire = (v: string) => sync.edit((d) => S.childText(d, "elements", props.id, "text").update(v));
  return (
    <Show when={el()}>
      <Show
        when={el().kind === "carte"}
        fallback={
          <textarea
            aria-label="Texte de la note"
            placeholder="Écris une idée, une question, une hypothèse…"
            value={el().text}
            onInput={(e) => ecrire(e.currentTarget.value)}
          />
        }
      >
        <input class="carte-titre" aria-label="Titre de la carte" value={el().text} onInput={(e) => ecrire(e.currentTarget.value)} />
        <Show
          when={apercuDe(el())}
          fallback={
            <Show
              when={!estNavigateur(el())}
              fallback={<NavigateurVue sync={sync} agents={props.agents} onReglages={reglages} />}
            >
              <CarteVue
                sync={sync}
                id={props.id}
                modeles={modeles.latest ?? []}
                onCode={() => setFenetre("code")}
                onReglages={reglages}
              />
            </Show>
          }
        >
          <ApercuVue sync={sync} id={props.id} onReglages={reglages} />
        </Show>
        <Show when={fenetre() === "code"}>
          <EditeurCarte sync={sync} id={props.id} onClose={fermer} />
        </Show>
        <Show when={fenetre() === "reglages"}>
          <ReglagesCarte
            sync={sync}
            id={props.id}
            modeles={modeles.latest ?? []}
            agents={props.agents}
            onChange={relireModeles}
            onClose={fermer}
          />
        </Show>
      </Show>
    </Show>
  );
}
