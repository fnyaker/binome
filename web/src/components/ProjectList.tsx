import { For, Show, createResource, createSignal } from "solid-js";

import { api, localActor, setLocalName } from "../api";
import AgentsPanel from "./AgentsPanel";

export default function ProjectList(props: { onOpen: (id: string) => void }) {
  const [projects, { refetch }] = createResource(api.listProjects);
  const [name, setName] = createSignal("");
  const [me, setMe] = createSignal(localActor().name);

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

      <h2>Agents sur ce PC</h2>
      <p class="muted small">
        Binome se connecte tout seul aux agents installés (Claude Code, Codex, opencode, Qwen Code…) et
        aux serveurs de modèles locaux.
      </p>
      <AgentsPanel />

      <h2>Projets</h2>
      <ul class="projects">
        <For each={projects()} fallback={<li class="muted">Aucun projet pour l'instant.</li>}>
          {(p) => (
            <li>
              <button class="link" onClick={() => props.onOpen(p.id)}>
                {p.name}
              </button>
              <span class="muted">modifié le {new Date(p.updatedAt).toLocaleString("fr-FR")}</span>
            </li>
          )}
        </For>
      </ul>
    </main>
  );
}
