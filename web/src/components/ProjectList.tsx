import { For, Show, createResource, createSignal } from "solid-js";

import { ProjectInfo, api, localActor, setLocalName } from "../api";
import HarnessPanel from "./HarnessPanel";
import DeleteProjectDialog from "./DeleteProjectDialog";
import SettingsDialog from "./SettingsDialog";

export default function ProjectList(props: { onOpen: (id: string) => void }) {
  const [projects, { refetch }] = createResource(api.listProjects);
  const [name, setName] = createSignal("");
  const [me, setMe] = createSignal(localActor().name);
  const [showSettings, setShowSettings] = createSignal(false);
  const [deleting, setDeleting] = createSignal<ProjectInfo | null>(null);

  const create = async (e: Event) => {
    e.preventDefault();
    const p = await api.createProject(name());
    setName("");
    await refetch();
    props.onOpen(p.id);
  };

  return (
    <main class="home">
      <header>
        <button class="icon settings-button" title="Réglages" onClick={() => setShowSettings(true)}>
          Réglages
        </button>
        <h1>Binome</h1>
        <p class="muted">Chercher à deux : toi et le modèle, sur le même canevas.</p>
      </header>

      <label class="me">
        Ton nom
        <input
          value={me()}
          onChange={(e) => {
            setLocalName(e.currentTarget.value);
            setMe(localActor().name);
          }}
        />
      </label>

      <form class="new-project" onSubmit={create}>
        <input
          placeholder="Nouveau projet, par exemple « Calcul quantique »"
          value={name()}
          onInput={(e) => setName(e.currentTarget.value)}
        />
        <button type="submit">Créer</button>
      </form>

      <Show when={projects.error}>
        <p class="error">
          Le moteur refuse l'accès. Ouvre Binome depuis le lien affiché dans le terminal.
        </p>
      </Show>

      <h2>Harness sur ce PC</h2>
      <p class="muted small">
        Binome se connecte tout seul aux harness installés (Claude Code, Codex, opencode, Qwen Code, pi…).
        Un harness est le programme qui fait tourner une IA ; il peut fournir plusieurs agents à un projet.
      </p>
      <HarnessPanel />

      <h2>Projets</h2>
      <ul class="projects">
        <For each={projects()} fallback={<li class="muted">Aucun projet pour l'instant.</li>}>
          {(p) => (
            <li>
              <button class="link" onClick={() => props.onOpen(p.id)}>
                {p.name}
              </button>
              <span class="muted">
                modifié le {new Date(p.updatedAt).toLocaleString("fr-FR")}
                <button class="icon" title={`Supprimer ${p.name}`} onClick={() => setDeleting(p)}>
                  Supprimer
                </button>
              </span>
            </li>
          )}
        </For>
      </ul>

      <Show when={showSettings()}>
        <SettingsDialog onClose={() => setShowSettings(false)} />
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
