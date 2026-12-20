import { For, Show, createEffect, createResource, createSignal, on } from "solid-js";

import { ExtraFolder, ProjectAgent, ProjectInfo, ProjectSettingsBody, WriteMode, api } from "../api";
import {
  agentSees,
  effectiveFolders,
  errorText,
  inherited,
  renameInSelections,
  setSelection,
  toggleFolder,
  workdirLabel,
} from "../dossiers";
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
import FolderPicker from "./FolderPicker";
import FoldersSection from "./FoldersSection";
import Modal from "./Modal";
import { OptionSelect } from "./SettingsDialog";

/** Agents du projet (le premier est l'agent par défaut), mode d'écriture,
 * apparence, dossiers partagés et dossier de travail. */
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
  const [folders, setFolders] = createSignal<ExtraFolder[]>(props.project.extraFolders ?? []);
  const [workdir, setWorkdir] = createSignal<string | null>(props.project.workdir ?? null);
  const [pickingWorkdir, setPickingWorkdir] = createSignal(false);
  const [workdirError, setWorkdirError] = createSignal<string | null>(null);
  const [adding, setAdding] = createSignal("");
  // Erreur de nom par identifiant d'agent.
  const [errors, setErrors] = createSignal<Record<string, string>>({});

  // Les enregistrements partent un par un : deux changements rapprochés
  // (renommer puis choisir un modèle) arrivent au moteur dans l'ordre.
  const enregistrer = enSerie((body: ProjectSettingsBody) => api.projectSettings(props.project.id, body));
  const save = async (
    list: ProjectAgent[],
    writeMode: WriteMode | null,
    couleur = accent(),
    dossiers = folders(),
    travail = workdir(),
  ) => {
    setAgents(list);
    setMode(writeMode);
    setAccent(couleur);
    setFolders(dossiers);
    setWorkdir(travail);
    const info = await enregistrer({ agents: list, writeMode, accent: couleur, extraFolders: dossiers, workdir: travail });
    props.onSaved(info);
    return info;
  };
  // Dossiers et dossier de travail sont vérifiés par le moteur : un refus remet
  // l'état d'avant et rend le message ; une réussite reprend les chemins normalisés.
  const saveFolders = async (dossiers: ExtraFolder[], list = agents(), travail = workdir()): Promise<string | null> => {
    const before = { list: agents(), dossiers: folders(), travail: workdir() };
    try {
      const info = await save(list, mode(), accent(), dossiers, travail);
      setFolders(info.extraFolders ?? []);
      setWorkdir(info.workdir ?? null);
      return null;
    } catch (e) {
      setAgents(before.list);
      setFolders(before.dossiers);
      setWorkdir(before.travail);
      return errorText(e);
    }
  };
  const chooseWorkdir = async (path: string | null) => {
    setPickingWorkdir(false);
    setWorkdirError(await saveFolders(folders(), agents(), path));
  };
  const appFolders = () => settings()?.extraFolders ?? [];
  const visible = () => effectiveFolders(appFolders(), folders());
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
                <th>Dossiers</th>
                <th />
              </tr>
            </thead>
            <tbody>
              <For
                each={agents()}
                fallback={
                  <tr>
                    <td colSpan={7} class="muted small">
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
                      <td>
                        <select
                          class="folders-choice"
                          aria-label={`Dossiers de ${pa.name}`}
                          value={pa.folders == null ? "tous" : "selection"}
                          onChange={(e) =>
                            save(
                              setSelection(
                                agents(),
                                pa.id,
                                e.currentTarget.value === "tous" ? null : visible().map((f) => f.name),
                              ),
                              mode(),
                            )
                          }
                        >
                          <option value="tous">Tous</option>
                          <option value="selection">Sélection</option>
                        </select>
                        <Show when={pa.folders != null}>
                          <div class="agent-folders">
                            <For each={visible()} fallback={<span class="muted small">Aucun dossier.</span>}>
                              {(f) => (
                                <label class="small">
                                  <input
                                    type="checkbox"
                                    aria-label={`${pa.name} voit ${f.name}`}
                                    checked={agentSees(pa, f.name)}
                                    onChange={() => save(toggleFolder(agents(), pa.id, f.name), mode())}
                                  />{" "}
                                  {f.name}
                                </label>
                              )}
                            </For>
                          </div>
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
        <FoldersSection
          folders={folders()}
          inherited={inherited(appFolders(), folders())}
          onPc={settings()?.containers === "off"}
          onChange={(list, renamed) =>
            saveFolders(list, renamed ? renameInSelections(agents(), renamed.from, renamed.to) : agents())
          }
        />
        <section>
          <h3>Dossier de travail</h3>
          <p class="muted small">
            Le dossier où travaillent les agents, en lecture et écriture ; dans un conteneur, il est monté sur /projet.
          </p>
          <p class="mono small workdir">{workdirLabel(workdir())}</p>
          <Show
            when={pickingWorkdir()}
            fallback={
              <div class="inline-form">
                <button onClick={() => setPickingWorkdir(true)}>Choisir un dossier de travail</button>
                <Show when={workdir()}>
                  <button class="link" onClick={() => chooseWorkdir(null)}>
                    Revenir à espace-agents
                  </button>
                </Show>
              </div>
            }
          >
            <FolderPicker
              title="Choisir le dossier de travail"
              onPick={(path) => chooseWorkdir(path)}
              onCancel={() => setPickingWorkdir(false)}
            />
          </Show>
          <Show when={workdirError()}>
            <p class="error small" role="alert">
              {workdirError()}
            </p>
          </Show>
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
