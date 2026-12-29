// Les cartes sur téléphone (docs/telephone.md) : le canevas en liste, puis un
// élément à la fois, en plein écran.

import { For, type JSX, Show, createEffect, createMemo, createSignal } from "solid-js";

import { apercuDe } from "../apercu";
import { estCode } from "../code";
import { estEquipe } from "../equipe";
import { estTerminal } from "../terminal";
import { estTournoi } from "../tournoi";
import { estDesFlux } from "../flux/modele";
import { estConnaissances } from "../connaissances";
import { estMethodes } from "../methodes";
import { estRecherche } from "../recherche";
import { estCroquis } from "../croquis";
import { estCarteImage } from "../image";
import { estFichier } from "../fichier";
import { estHublot } from "../hublot/carte";
import { estNavigateur } from "../navigateur";
import { plier } from "../cadres";
import { estQualite } from "../qualite";
import { type CarteListee, iconeDe, listeCartes, voisines } from "../cartes/liste";
import type { ProjectAgent } from "../api";
import * as S from "../schema";
import type { ProjectSync } from "../sync";
import ApercuVue from "./ApercuVue";
import CodeVue from "./CodeVue";
import ConnaissancesVue from "./ConnaissancesVue";
import MethodesVue from "./MethodesVue";
import RechercheVue from "./RechercheVue";
import CroquisVue from "./CroquisVue";
import ImageVue from "./ImageVue";
import FichierVue from "./FichierVue";
import CarteHublot from "./CarteHublot";
import CarteTerminal from "./CarteTerminal";
import CarteVue from "./CarteVue";
import Chemin from "./Chemin";
import EquipeVue from "./EquipeVue";
import TournoiVue from "./TournoiVue";
import NavigateurVue from "./NavigateurVue";
import QualiteVue from "./QualiteVue";
import EditeurCarte from "./EditeurCarte";
import Icone from "./Icone";
import ReglagesCarte from "./ReglagesCarte";
import CarteDesFlux from "./flux/FluxVue";
import { creerListeModeles } from "./listeModeles";
import "../canevas.css";
import "../reperes.css";
import { tr, trn } from "../langues/langue";

export default function CartesTelephone(props: {
  sync: ProjectSync;
  canvasId: string;
  onNavigate: (id: string) => void;
  /** L'élément en plein écran, tenu par l'historique du navigateur (couche.ts). */
  ouverte: string | null;
  onOuvrir: (id: string) => void;
  onFermer: () => void;
  agents: ProjectAgent[];
}) {
  const { sync } = props;
  const st = sync.state;
  // En lecture seule, rien ne se déplie : un cadre plié montre quand même ses cartes.
  const liste = createMemo(() => listeCartes(st.elements, props.canvasId, sync.readOnly()));
  /** Avec celles des cadres pliés : une carte qu'on y ouvre reste ouverte. */
  const toutes = createMemo(() => listeCartes(st.elements, props.canvasId, true));
  const place = () => (props.ouverte ? voisines(toutes(), props.ouverte) : null);
  // La carte ouverte a disparu (supprimée ailleurs) : retour à la liste.
  createEffect(() => props.ouverte && !place() && props.onFermer());

  const noter = () => {
    let id = "";
    sync.edit((d) => (id = S.createNote(d, props.canvasId, 0, 0)), tr("nouvelle note"));
    // Lecture seule : rien n'a été écrit.
    if (id) props.onOuvrir(id);
  };

  return (
    <Show
      when={place() && props.ouverte}
      keyed
      fallback={
        <main class="cartes-telephone" aria-label={tr("Cartes du canevas")}>
          <Chemin sync={sync} canvasId={props.canvasId} onNavigate={props.onNavigate} />
          <ul class="liste-cartes" role="list">
            <For
              each={liste()}
              fallback={
                <li class="vide">
                  {tr("Rien sur ce canevas")}
                  <button onClick={noter}>
                    <Icone nom="note" />
                    {tr("Écrire une note")}
                  </button>
                </li>
              }
            >
              {(c) => (
                <Show when={!c.cadre} fallback={<LigneCadre sync={sync} carte={c} />}>
                <li classList={{ dedans: c.dedans }}>
                  <button onClick={() => (c.canevas ? props.onNavigate(c.canevas) : props.onOuvrir(c.id))}>
                    <Icone nom={c.icone} />
                    <span class="liste-titre">{c.titre}</span>
                    <span class="etiquette">{c.type}</span>
                    <Icone nom="chevron" taille={16} />
                  </button>
                </li>
                </Show>
              )}
            </For>
          </ul>
        </main>
      }
    >
      {(id) => (
        <main class="carte-ouverte" aria-label={tr("Carte ouverte")}>
          <Contenu sync={sync} id={id} agents={props.agents} />
          <nav class="barre-carte" aria-label={tr("Cartes")}>
            <button aria-label={tr("Retour à la liste")} onClick={props.onFermer}>
              <Icone nom="retour" />
              {tr("Retour")}
            </button>
            <button
              class="precedente"
              aria-label={tr("Carte précédente")}
              disabled={!place()?.precedente}
              onClick={() => props.onOuvrir(place()!.precedente!)}
            >
              <Icone nom="chevron" />
            </button>
            <span class="carte-rang mono">
              {place()?.rang} / {place()?.total}
            </span>
            <button
              aria-label={tr("Carte suivante")}
              disabled={!place()?.suivante}
              onClick={() => props.onOuvrir(place()!.suivante!)}
            >
              <Icone nom="chevron" />
            </button>
          </nav>
        </main>
      )}
    </Show>
  );
}

/** Un cadre, ligne-titre de ses cartes : l'appuyer le plie ou le déplie. */
function LigneCadre(props: { sync: ProjectSync; carte: CarteListee }) {
  const { plie, nombre } = props.carte.cadre!;
  return (
    <li>
      <button
        aria-expanded={!plie}
        onClick={() => props.sync.edit((d) => plier(d, props.carte.id, !plie), plie ? tr("cadre déplié") : tr("cadre plié"))}
      >
        <Icone nom="cadre" />
        <span class="liste-titre">
          <strong>{props.carte.titre}</strong>
        </span>
        <span class="etiquette">{trn(nombre, "{n} élément", "{n} éléments")}</span>
        <Icone nom="chevron" taille={16} />
      </button>
    </li>
  );
}

function Contenu(props: { sync: ProjectSync; id: string; agents: ProjectAgent[] }) {
  const { sync } = props;
  const el = () => sync.state.elements[props.id];
  const [modeles, relireModeles] = creerListeModeles(sync);
  const [fenetre, setFenetre] = createSignal<"code" | "reglages" | null>(null);
  const reglages = () => setFenetre("reglages");
  const fermer = () => setFenetre(null);
  const ecrire = (v: string) => sync.edit((d) => S.childText(d, "elements", props.id, "text").update(v), undefined, props.id);
  const entete = (actions?: JSX.Element) => (
    <header class="carte-entete">
      <Icone nom={iconeDe(el())} />
      <Show when={el().kind === "carte"} fallback={<span class="etiquette">{tr("Note")}</span>}>
        <input
          class="carte-titre"
          aria-label={tr("Titre de la carte")}
          placeholder={tr("Sans titre")}
          value={el().text}
          onInput={(e) => ecrire(e.currentTarget.value)}
        />
      </Show>
      {actions}
    </header>
  );
  return (
    <Show when={el()}>
      <Show
        when={el().kind === "carte"}
        fallback={
          <>
            {entete()}
            <textarea
              aria-label={tr("Texte de la note")}
              placeholder={tr("Écris une idée, une question, une hypothèse…")}
              value={el().text}
              onInput={(e) => ecrire(e.currentTarget.value)}
            />
          </>
        }
      >
        <Show
          when={apercuDe(el())}
          fallback={
            <Show
              when={!estHublot(el())}
              fallback={<CarteHublot sync={sync} id={props.id} agents={props.agents} entete={entete} onReglages={reglages} />}
            >
            <Show
              when={!estNavigateur(el())}
              fallback={<NavigateurVue sync={sync} agents={props.agents} entete={entete} onReglages={reglages} />}
            >
              <Show when={!estQualite(el())} fallback={<QualiteVue sync={sync} entete={entete} />}>
              <Show
                when={!estCode(el())}
                fallback={<CodeVue sync={sync} id={props.id} agents={props.agents} entete={entete} onReglages={reglages} />}
              >
              <Show
                when={!estFichier(el())}
                fallback={<FichierVue sync={sync} id={props.id} agents={props.agents} entete={entete} onReglages={reglages} />}
              >
              <Show when={!estMethodes(el())} fallback={<MethodesVue sync={sync} id={props.id} entete={entete} onReglages={reglages} />}>
              <Show when={!estRecherche(el())} fallback={<RechercheVue sync={sync} id={props.id} entete={entete} onReglages={reglages} />}>
              <Show
                when={!estConnaissances(el())}
                fallback={<ConnaissancesVue sync={sync} id={props.id} agents={props.agents} entete={entete} onReglages={reglages} />}
              >
              <Show when={!estTerminal(el())} fallback={<CarteTerminal sync={sync} id={props.id} entete={entete} onReglages={reglages} />}>
              <Show when={!estEquipe(el())} fallback={<EquipeVue sync={sync} id={props.id} agents={props.agents} entete={entete} />}>
              <Show when={!estTournoi(el())} fallback={<TournoiVue sync={sync} id={props.id} agents={props.agents} entete={entete} />}>
              <Show when={!estCarteImage(el())} fallback={<ImageVue sync={sync} id={props.id} entete={entete} onReglages={reglages} />}>
              <Show
                when={!estCroquis(el())}
                fallback={<CroquisVue sync={sync} id={props.id} agents={props.agents} entete={entete} onReglages={reglages} />}
              >
              <Show when={!estDesFlux(el())} fallback={<CarteDesFlux sync={sync} id={props.id} agents={props.agents} entete={entete} />}>
                <CarteVue
                  sync={sync}
                  id={props.id}
                  modeles={modeles.latest ?? []}
                  entete={entete}
                  onCode={() => setFenetre("code")}
                  onReglages={reglages}
                />
              </Show>
              </Show>
              </Show>
              </Show>
              </Show>
              </Show>
              </Show>
              </Show>
              </Show>
              </Show>
              </Show>
              </Show>
            </Show>
            </Show>
          }
        >
          <ApercuVue sync={sync} id={props.id} agents={props.agents} entete={entete} onReglages={reglages} />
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
