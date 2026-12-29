import { For, Show, createResource, createSignal } from "solid-js";

import { offrir } from "../actions";
import { ProjectInfo, api, localActor, setLocalName } from "../api";
import { errorText } from "../dossiers";
import { ilYA } from "../quand";
import DeleteProjectDialog from "./DeleteProjectDialog";
import HarnessPanel from "./HarnessPanel";
import Icone from "./Icone";
import ImporterProjet from "./ImporterProjet";
import NouveauProjet from "./NouveauProjet";
import SansInternet from "./SansInternet";
import { Cloche, FenetreNouvelles, allerVoir } from "./Nouvelles";
import { BoutonPalette, reglagesApplication } from "./Palette";
import SettingsDialog from "./SettingsDialog";
import { region, tr } from "../langues/langue";

export default function ProjectList(props: { onOpen: (id: string) => void; nouvelles?: boolean }) {
  const [projects, { refetch }] = createResource(api.listProjects);
  const [name, setName] = createSignal("");
  const [me, setMe] = createSignal(localActor().name);
  /** Le réglage à montrer en ouvrant les réglages, ou aucun en particulier ; `null` : fermés. */
  const [reglages, setReglages] = createSignal<{ montrer?: string } | null>(null);
  const [deleting, setDeleting] = createSignal<ProjectInfo | null>(null);
  const [nouvelles, setNouvelles] = createSignal(props.nouvelles ?? false);
  const [avecModele, setAvecModele] = createSignal(false);
  const [importer, setImporter] = createSignal(false);
  const [echec, setEchec] = createSignal<string | null>(null);

  let champNom!: HTMLInputElement;
  offrir({
    gestes: { nouveauProjet: () => champNom.focus(), projetModele: () => setAvecModele(true), importer: () => setImporter(true), nouvelles: () => setNouvelles(true), reglages: () => setReglages({}) },
    autres: () => reglagesApplication((montrer) => setReglages({ montrer })),
  });

  const create = async (e: Event) => {
    e.preventDefault();
    try {
      const p = await api.createProject(name());
      props.onOpen(p.id);
    } catch (e) {
      setEchec(tr("Création impossible : {erreur}", { erreur: errorText(e) }));
    }
  };

  return (
    <main class="home">
      <header>
        <h1>{tr("Binome")}</h1>
        <BoutonPalette />
        <SansInternet />
        <Cloche onOuvrir={() => setNouvelles(true)} />
        <button class="ghost settings-button" title={tr("Réglages")} onClick={() => setReglages({})}>
          <Icone nom="reglages" />
          {tr("Réglages")}
        </button>
      </header>

      <form class="new-project" onSubmit={create}>
        <input
          ref={champNom}
          aria-label={tr("Nom du nouveau projet")}
          placeholder={tr("Nom du nouveau projet")}
          value={name()}
          onInput={(e) => setName(e.currentTarget.value)}
        />
        <button type="submit" class="primary">{tr("Créer")}</button>
      </form>
      <div class="departs">
        <button class="depart-modele" onClick={() => setAvecModele(true)}>
          <Icone nom="modele" />
          {tr("Partir d'un modèle…")}
        </button>
        <button class="depart-modele" onClick={() => setImporter(true)}>
          <Icone nom="dossier" />
          {tr("Importer un projet…")}
        </button>
      </div>
      <Show when={echec()}>
        <p class="error" role="alert">{echec()}</p>
      </Show>

      <section>
        <h2 class="etiquette">{tr("Projets")}</h2>
        <Show
          when={!projects.error}
          fallback={
            <div class="erreur" role="alert">
              <strong>{tr("Projets inaccessibles")}</strong>
              <p>{tr("Le moteur refuse l'accès ou ne répond pas. Ouvre Binome depuis le lien affiché dans le terminal.")}</p>
              <button onClick={() => void refetch()}>{tr("Réessayer")}</button>
            </div>
          }
        >
          <Show when={projects()} fallback={<p class="muted">{tr("Chargement…")}</p>}>
            {(liste) => (
              <ul class="projects">
                <For each={liste()} fallback={<li class="vide">{tr("Aucun projet")}</li>}>
                  {(p) => (
                    <li>
                      <button
                        class="link"
                        aria-labelledby={`nom-${p.id}`}
                        aria-describedby={`etat-${p.id}`}
                        onClick={() => props.onOpen(p.id)}
                      >
                        <span class="projet-nom" id={`nom-${p.id}`}>{p.name}</span>
                        <span class="projet-etat" id={`etat-${p.id}`}>
                          <Show when={p.archived}>
                            <span class="chip">{tr("archivé")}</span>
                          </Show>
                          <time class="muted" datetime={p.updatedAt} title={new Date(p.updatedAt).toLocaleString(region())}>
                            {ilYA(p.updatedAt, Date.now())}
                          </time>
                        </span>
                      </button>
                      <button class="icon" title={tr("Supprimer {name}", { name: p.name })} aria-label={tr("Supprimer {name}", { name: p.name })} onClick={() => setDeleting(p)}>
                        <Icone nom="supprimer" />
                      </button>
                    </li>
                  )}
                </For>
              </ul>
            )}
          </Show>
        </Show>
      </section>

      <section>
        <h2 class="etiquette">{tr("Harness de ce PC")}</h2>
        <HarnessPanel onInstaller={() => setReglages({ montrer: tr("Installer un harness") })} />
      </section>

      <label class="me">
        {tr("Ton nom")}
        <input
          value={me()}
          onChange={(e) => {
            setLocalName(e.currentTarget.value);
            setMe(localActor().name);
          }}
        />
      </label>

      <Show when={avecModele()}>
        <NouveauProjet nom={name()} onNom={setName} onCree={(p) => props.onOpen(p.id)} onClose={() => setAvecModele(false)} />
      </Show>
      <Show when={importer()}>
        <ImporterProjet onOuvrir={props.onOpen} onImporte={() => void refetch()} onClose={() => setImporter(false)} />
      </Show>
      <Show when={reglages()}>
        {(r) => <SettingsDialog montrer={r().montrer} onClose={() => setReglages(null)} />}
      </Show>
      <Show when={nouvelles()}>
        <FenetreNouvelles
          onAller={(projet, ou) => {
            if (ou.t !== "reglage") return allerVoir(projet, ou);
            setNouvelles(false);
            setReglages({ montrer: ou.id });
          }}
          onClose={() => setNouvelles(false)}
        />
      </Show>
      <Show when={deleting()} keyed>
        {(p) => (
          <DeleteProjectDialog
            project={p}
            onClose={() => setDeleting(null)}
            onDeleted={() => {
              setDeleting(null);
              refetch();
            }}
          />
        )}
      </Show>
    </main>
  );
}
