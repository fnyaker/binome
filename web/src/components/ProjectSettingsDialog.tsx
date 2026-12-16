import { For, Show, createResource, createSignal } from "solid-js";

import { ProjectAgent, ProjectInfo, WriteMode, api } from "../api";
import {
  addProjectAgent,
  makeDefaultAgent,
  optionOf,
  removeProjectAgent,
  updateProjectAgent,
} from "../settings";
import Modal from "./Modal";
import { OptionSelect } from "./SettingsDialog";

/** Agents du projet (un par défaut, ou plusieurs) et mode d'écriture. */
export default function ProjectSettingsDialog(props: {
  project: ProjectInfo;
  onSaved: (p: ProjectInfo) => void;
  onClose: () => void;
}) {
  const [settings] = createResource(api.settings);
  const [discovery] = createResource(api.agents);
  const [agents, setAgents] = createSignal<ProjectAgent[]>(props.project.agents);
  const [mode, setMode] = createSignal<WriteMode | null>(props.project.writeMode ?? null);
  const [adding, setAdding] = createSignal("");

  const save = async (list: ProjectAgent[], writeMode: WriteMode | null) => {
    setAgents(list);
    setMode(writeMode);
    props.onSaved(await api.projectSettings(props.project.id, { agents: list, writeMode }));
  };
  const detected = (id: string) => discovery()?.agents.find((a) => a.id === id);
  const available = () =>
    (discovery()?.agents ?? []).filter(
      (a) => settings() && (settings()!.agents[a.id]?.enabled ?? true) && !agents().some((p) => p.id === a.id),
    );

  return (
    <Modal title="Réglages du projet" onClose={props.onClose} wide>
      <div class="settings">
        <section>
          <h3>Agents du projet</h3>
          <p class="muted small">Le premier est l'agent par défaut. À plusieurs, ils pourront se parler dans des canaux que tu vois toujours.</p>
          <table class="agents-table">
            <thead>
              <tr>
                <th>Agent</th>
                <th>Modèle</th>
                <th>Effort</th>
                <th />
              </tr>
            </thead>
            <tbody>
              <For
                each={agents()}
                fallback={
                  <tr>
                    <td colSpan={4} class="muted small">
                      Aucun agent : ajoute-en un ci-dessous.
                    </td>
                  </tr>
                }
              >
                {(pa, i) => {
                  const a = () => detected(pa.id);
                  return (
                    <tr>
                      <td>
                        <span class="agent-name">{a()?.name ?? pa.id}</span>
                        <Show when={i() === 0}>
                          <span class="chip ready">par défaut</span>
                        </Show>
                        <Show when={!a()}>
                          <div class="error small">absent de ce PC</div>
                        </Show>
                      </td>
                      <td>
                        <OptionSelect
                          label={`Modèle de ${pa.id}`}
                          option={a() && optionOf(a()!, "model")}
                          value={pa.model}
                          onChange={(model) => save(updateProjectAgent(agents(), pa.id, { model }), mode())}
                        />
                      </td>
                      <td>
                        <OptionSelect
                          label={`Effort de ${pa.id}`}
                          option={a() && optionOf(a()!, "thought_level")}
                          value={pa.effort}
                          onChange={(effort) => save(updateProjectAgent(agents(), pa.id, { effort }), mode())}
                        />
                      </td>
                      <td class="row-actions">
                        <Show when={i() > 0}>
                          <button class="link small" onClick={() => save(makeDefaultAgent(agents(), pa.id), mode())}>
                            Par défaut
                          </button>
                        </Show>
                        <button
                          class="icon"
                          title={`Retirer ${pa.id}`}
                          onClick={() => save(removeProjectAgent(agents(), pa.id), mode())}
                        >
                          ×
                        </button>
                      </td>
                    </tr>
                  );
                }}
              </For>
            </tbody>
          </table>
          <form
            class="inline-form"
            onSubmit={(e) => {
              e.preventDefault();
              if (adding() && settings()) save(addProjectAgent(agents(), adding(), settings()!), mode());
              setAdding("");
            }}
          >
            <select aria-label="Agent à ajouter" value={adding()} onChange={(e) => setAdding(e.currentTarget.value)}>
              <option value="">Choisir un agent…</option>
              <For each={available()}>{(a) => <option value={a.id}>{a.name}</option>}</For>
            </select>
            <button type="submit" disabled={!adding()}>
              Ajouter
            </button>
          </form>
        </section>
        <section>
          <h3>Écriture des agents</h3>
          <select
            aria-label="Mode d'écriture du projet"
            value={mode() ?? ""}
            onChange={(e) => save(agents(), (e.currentTarget.value || null) as WriteMode | null)}
          >
            <option value="">Comme dans les réglages ({settings()?.writeMode === "suggestion" ? "suggestion" : "directe, annulable"})</option>
            <option value="direct">Directe, annulable</option>
            <option value="suggestion">Suggestion à accepter</option>
          </select>
        </section>
      </div>
    </Modal>
  );
}
