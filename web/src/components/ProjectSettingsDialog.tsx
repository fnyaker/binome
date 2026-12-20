import { For, Show, createEffect, createResource, createSignal, on } from "solid-js";

import { ProjectAgent, ProjectInfo, WriteMode, api } from "../api";
import {
  addAgent,
  agentNameError,
  agentRole,
  enSerie,
  sameIds,
  makeDefaultAgent,
  optionOf,
  removeAgent,
  toggleDuplicable,
  updateAgent,
} from "../settings";
import AccentField from "./AccentField";
import Modal from "./Modal";
import { OptionSelect } from "./SettingsDialog";

/** Agents du projet (le premier est l'agent par défaut) et mode d'écriture. */
export default function ProjectSettingsDialog(props: {
  project: ProjectInfo;
  onSaved: (p: ProjectInfo) => void;
  onClose: () => void;
}) {
  const [settings] = createResource(api.settings);
  const [discovery] = createResource(api.harnesses);
  const [agents, setAgents] = createSignal<ProjectAgent[]>(props.project.agents);
  // Liste mise à jour de l'extérieur (création ou arrêt de sous-agents).
  // Seul un changement de la liste des ids est repris : la réponse de notre
  // propre enregistrement ne doit pas recréer les lignes (et la saisie en cours).
  createEffect(
    on(
      () => props.project.agents,
      (list) => {
        if (!sameIds(list, agents())) setAgents(list);
      },
      { defer: true },
    ),
  );
  const [mode, setMode] = createSignal<WriteMode | null>(props.project.writeMode ?? null);
  const [accent, setAccent] = createSignal<string | null>(props.project.accent ?? null);
  const [adding, setAdding] = createSignal("");
  // Erreur de nom par identifiant d'agent.
  const [errors, setErrors] = createSignal<Record<string, string>>({});

  // Les enregistrements partent un par un : deux changements rapprochés
  // (renommer puis choisir un modèle) arrivent au moteur dans l'ordre.
  const enregistrer = enSerie((body: { agents: ProjectAgent[]; writeMode: WriteMode | null; accent: string | null }) =>
    api.projectSettings(props.project.id, body),
  );
  const save = async (list: ProjectAgent[], writeMode: WriteMode | null, couleur = accent()) => {
    setAgents(list);
    setMode(writeMode);
    setAccent(couleur);
    props.onSaved(await enregistrer({ agents: list, writeMode, accent: couleur }));
  };
  const rename = (id: string, name: string) => {
    const error = agentNameError(agents(), id, name);
    setErrors({ ...errors(), [id]: error ?? "" });
    if (!error) save(updateAgent(agents(), id, { name: name.trim() }), mode());
  };
  const harnessOf = (id: string) => discovery()?.harnesses.find((h) => h.id === id);
  // Harness détectés et actifs ; le même peut être choisi plusieurs fois.
  const available = () =>
    (discovery()?.harnesses ?? []).filter((h) => settings() && (settings()!.harnesses[h.id]?.enabled ?? true));

  return (
    <Modal title="Réglages du projet" onClose={props.onClose} wide>
      <div class="settings">
        <section>
          <h3>Agents du projet</h3>
          <p class="muted small">Le premier est l'agent par défaut. Un harness peut fournir plusieurs agents ; à plusieurs, ils pourront se parler dans des canaux que tu vois toujours.</p>
          <table class="agents-table">
            <thead>
              <tr>
                <th>Nom</th>
                <th>Harness</th>
                <th>Modèle</th>
                <th>Effort</th>
                <th>Dupliquable</th>
                <th />
              </tr>
            </thead>
            <tbody>
              <For
                each={agents()}
                fallback={
                  <tr>
                    <td colSpan={6} class="muted small">
                      Aucun agent : ajoute-en un ci-dessous.
                    </td>
                  </tr>
                }
              >
                {(pa, i) => {
                  const h = () => harnessOf(pa.harness);
                  return (
                    <tr>
                      <td>
                        <input
                          class="agent-name-input"
                          aria-label={`Nom de l'agent ${pa.name}`}
                          value={pa.name}
                          onChange={(e) => rename(pa.id, e.currentTarget.value)}
                        />
                        <Show when={errors()[pa.id]}>
                          <div class="error">
                            <small>{errors()[pa.id]}</small>
                          </div>
                        </Show>
                      </td>
                      <td>
                        <span>{h()?.name ?? pa.harness}</span>
                        <Show when={!h()}>
                          <div class="error small">absent de ce PC</div>
                        </Show>
                      </td>
                      <td>
                        <OptionSelect
                          label={`Modèle de ${pa.name}`}
                          option={h() && optionOf(h()!, "model")}
                          value={pa.model}
                          onChange={(model) => save(updateAgent(agents(), pa.id, { model }), mode())}
                        />
                      </td>
                      <td>
                        <OptionSelect
                          label={`Effort de ${pa.name}`}
                          option={h() && optionOf(h()!, "thought_level")}
                          value={pa.effort}
                          onChange={(effort) => save(updateAgent(agents(), pa.id, { effort }), mode())}
                        />
                      </td>
                      <td>
                        <Show
                          when={!pa.spawnedBy}
                          fallback={<span class="muted small">{agentRole(agents(), pa)}</span>}
                        >
                          <input
                            type="checkbox"
                            aria-label={`${pa.name} dupliquable`}
                            checked={!!pa.duplicable}
                            onChange={() => save(toggleDuplicable(agents(), pa.id), mode())}
                          />
                        </Show>
                      </td>
                      <td class="row-actions">
                        <Show when={!pa.spawnedBy}>
                          <Show
                            when={i() > 0}
                            fallback={<span class="chip ready">par défaut</span>}
                          >
                            <button class="link small" onClick={() => save(makeDefaultAgent(agents(), pa.id), mode())}>
                              Par défaut
                            </button>
                          </Show>
                        </Show>
                        <button
                          class="icon"
                          title={`Retirer ${pa.name}`}
                          onClick={() => save(removeAgent(agents(), pa.id), mode())}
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
              if (adding() && settings()) save(addAgent(agents(), adding(), settings()!), mode());
            }}
          >
            <select aria-label="Harness de l'agent" value={adding()} onChange={(e) => setAdding(e.currentTarget.value)}>
              <option value="">Choisir un harness…</option>
              <For each={available()}>{(h) => <option value={h.id}>{h.name}</option>}</For>
            </select>
            <button type="submit" disabled={!adding()}>
              Ajouter un agent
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
        <section>
          <h3>Apparence</h3>
          <AccentField
            label="Accent du projet"
            inherit="Comme dans les réglages"
            value={accent()}
            onChange={(c) => save(agents(), mode(), c)}
          />
        </section>
      </div>
    </Modal>
  );
}
