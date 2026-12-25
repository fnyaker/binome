import { For, Show, createEffect, createResource, createSignal, on } from "solid-js";

import { ExtraFolder, Overrides, ProjectAgent, ProjectInfo, ProjectSettingsBody, ServeurMcp, api } from "../api";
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
import { overridesOf } from "../heritage";
import { basculer, effectifs, herites, renommer } from "../serveursMcp";
import {
  addAgent,
  agentNameError,
  agentRole,
  enSerie,
  sameIds,
  makeDefaultAgent,
  optionOf,
  removeAgent,
  replaceAgent,
  toggleDuplicable,
  updateAgent,
} from "../settings";
import { contexteHerite, jetons } from "../contexte";
import AccentField from "./AccentField";
import ChampContexte from "./ChampContexte";
import FolderPicker from "./FolderPicker";
import FoldersSection from "./FoldersSection";
import Modal from "./Modal";
import ReglagesHerites from "./ReglagesHerites";
import SecretsSection from "./SecretsSection";
import ServeursMcpSection from "./ServeursMcpSection";
import { OptionSelect } from "./SettingsDialog";

/** Agents du projet (le premier est l'agent par défaut), réglages hérités,
 * dossiers partagés, dossier de travail, apparence et archivage. */
export default function ProjectSettingsDialog(props: {
  project: ProjectInfo;
  onSaved: (p: ProjectInfo) => void;
  onClose: () => void;
}) {
  const [settings] = createResource(api.settings);
  const [discovery] = createResource(api.harnesses);
  const [catalogue] = createResource(api.networkLists);
  const [voix] = createResource(() => api.voix().catch(() => undefined));
  const modeles = () =>
    (voix()?.models ?? []).filter((m) => m.usage === "transcription").map((m) => ({ valeur: m.id, libelle: m.name }));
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
  const [overrides, setOverrides] = createSignal<Overrides>(overridesOf(props.project));
  const [archived, setArchived] = createSignal(!!props.project.archived);
  const [accent, setAccent] = createSignal<string | null>(props.project.accent ?? null);
  const [folders, setFolders] = createSignal<ExtraFolder[]>(props.project.extraFolders ?? []);
  const [serveurs, setServeurs] = createSignal<ServeurMcp[]>(props.project.mcpServers ?? []);
  const [workdir, setWorkdir] = createSignal<string | null>(props.project.workdir ?? null);
  const [pickingWorkdir, setPickingWorkdir] = createSignal(false);
  const [workdirError, setWorkdirError] = createSignal<string | null>(null);
  const [adding, setAdding] = createSignal("");
  // Erreur de nom par identifiant d'agent.
  const [errors, setErrors] = createSignal<Record<string, string>>({});

  // Les enregistrements partent un par un : deux changements rapprochés
  // (renommer puis choisir un modèle) arrivent au moteur dans l'ordre.
  const enregistrer = enSerie((body: ProjectSettingsBody) => api.projectSettings(props.project.id, body));
  // Chaque enregistrement envoie tout l'état, avec ce qui change.
  const save = async (
    list: ProjectAgent[],
    change: Partial<{
      overrides: Overrides;
      accent: string | null;
      dossiers: ExtraFolder[];
      serveurs: ServeurMcp[];
      travail: string | null;
      archive: boolean;
    }> = {},
  ) => {
    const o = change.overrides ?? overrides();
    const couleur = "accent" in change ? change.accent! : accent();
    const dossiers = change.dossiers ?? folders();
    const mcp = change.serveurs ?? serveurs();
    const travail = "travail" in change ? change.travail! : workdir();
    const archive = change.archive ?? archived();
    setAgents(list);
    setOverrides(o);
    setAccent(couleur);
    setFolders(dossiers);
    setServeurs(mcp);
    setWorkdir(travail);
    setArchived(archive);
    const info = await enregistrer({
      ...o,
      agents: list,
      accent: couleur,
      extraFolders: dossiers,
      mcpServers: mcp,
      workdir: travail,
      archived: archive,
    });
    props.onSaved(info);
    return info;
  };
  // Un réglage refusé par le moteur : l'état d'avant revient, avec le message.
  const saveHerite = async (list: ProjectAgent[], o = overrides()): Promise<string | null> => {
    const avant = { agents: agents(), overrides: overrides() };
    try {
      await save(list, { overrides: o });
      return null;
    } catch (e) {
      setAgents(avant.agents);
      setOverrides(avant.overrides);
      return errorText(e);
    }
  };
  // Dossiers et dossier de travail sont vérifiés par le moteur : un refus remet
  // l'état d'avant et rend le message ; une réussite reprend les chemins normalisés.
  const saveFolders = async (dossiers: ExtraFolder[], list = agents(), travail = workdir()): Promise<string | null> => {
    const before = { list: agents(), dossiers: folders(), travail: workdir() };
    try {
      const info = await save(list, { dossiers, travail });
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
  // De même pour les serveurs MCP ; les sélections suivent un renommage.
  const saveServeurs = async (liste: ServeurMcp[], renomme?: { de: string; vers: string }): Promise<string | null> => {
    const avant = { agents: agents(), serveurs: serveurs() };
    try {
      const info = await save(renomme ? renommer(agents(), renomme.de, renomme.vers) : agents(), { serveurs: liste });
      setServeurs(info.mcpServers ?? []);
      return null;
    } catch (e) {
      setAgents(avant.agents);
      setServeurs(avant.serveurs);
      return errorText(e);
    }
  };
  const appServeurs = () => settings()?.mcpServers ?? [];
  const chooseWorkdir = async (path: string | null) => {
    setPickingWorkdir(false);
    setWorkdirError(await saveFolders(folders(), agents(), path));
  };
  const appFolders = () => settings()?.extraFolders ?? [];
  const visible = () => effectiveFolders(appFolders(), folders());
  const rename = (id: string, name: string) => {
    const error = agentNameError(agents(), id, name);
    setErrors({ ...errors(), [id]: error ?? "" });
    if (!error) save(updateAgent(agents(), id, { name: name.trim() }));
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
                <th>Contexte max</th>
                <th>Compacter à</th>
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
                    <td colSpan={9} class="muted small">
                      Aucun agent : ajoute-en un ci-dessous.
                    </td>
                  </tr>
                }
              >
                {(pa, i) => {
                  const h = () => harnessOf(pa.harness);
                  // Ce dont l'agent hérite : son modèle (ou celui du harness), puis le projet.
                  const herite = () =>
                    settings() &&
                    contexteHerite(
                      settings()!,
                      overrides(),
                      null,
                      pa.harness,
                      pa.model ?? (h() && optionOf(h()!, "model")?.currentValue) ?? null,
                    );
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
                          onChange={(model) => save(updateAgent(agents(), pa.id, { model }))}
                        />
                      </td>
                      <td>
                        <OptionSelect
                          label={`Effort de ${pa.name}`}
                          option={h() && optionOf(h()!, "thought_level")}
                          value={pa.effort}
                          onChange={(effort) => save(updateAgent(agents(), pa.id, { effort }))}
                        />
                      </td>
                      <td>
                        <ChampContexte
                          label={`Contexte max de ${pa.name}`}
                          cle="contextMax"
                          value={pa.contextMax}
                          placeholder={herite()?.max != null ? jetons(herite()!.max!) : "annoncé"}
                          onChange={(contextMax) => save(updateAgent(agents(), pa.id, { contextMax }))}
                        />
                      </td>
                      <td>
                        <ChampContexte
                          label={`Compacter ${pa.name} à`}
                          cle="compactAt"
                          value={pa.compactAt}
                          placeholder={herite() ? `${herite()!.compactAt} %` : ""}
                          onChange={(compactAt) => save(updateAgent(agents(), pa.id, { compactAt }))}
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
                            onChange={() => save(toggleDuplicable(agents(), pa.id))}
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
                                    onChange={() => save(toggleFolder(agents(), pa.id, f.name))}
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
                            <button class="link small" onClick={() => save(makeDefaultAgent(agents(), pa.id))}>
                              Par défaut
                            </button>
                          </Show>
                        </Show>
                        <button
                          class="icon"
                          title={`Retirer ${pa.name}`}
                          onClick={() => save(removeAgent(agents(), pa.id))}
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
              if (adding() && settings()) save(addAgent(agents(), adding(), settings()!));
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
        <Show when={settings()}>
          {(s) => (
            <ReglagesHerites
              settings={s()}
              projet={overrides()}
              agents={agents()}
              catalogue={catalogue()}
              onProjet={(o) => saveHerite(agents(), o)}
              onAgent={(a) => saveHerite(replaceAgent(agents(), a))}
              modeles={modeles()}
              serveurs={discovery()?.localServers}
            />
          )}
        </Show>
        <SecretsSection projet={{ id: props.project.id, agents: agents() }} />
        <FoldersSection
          folders={folders()}
          inherited={inherited(appFolders(), folders())}
          onPc={settings()?.containers === "off"}
          onChange={(list, renamed) =>
            saveFolders(list, renamed ? renameInSelections(agents(), renamed.from, renamed.to) : agents())
          }
        />
        <ServeursMcpSection
          serveurs={serveurs()}
          projet={{
            id: props.project.id,
            agents: agents(),
            herites: herites(appServeurs(), serveurs()),
            onAgent: (id, s) => save(basculer(agents(), id, effectifs(appServeurs(), serveurs()), s)),
          }}
          onChange={saveServeurs}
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
            onChange={(c) => save(agents(), { accent: c })}
          />
        </section>
        <section>
          <h3>Archivage</h3>
          <label class="small">
            <input
              type="checkbox"
              aria-label="Archiver le projet"
              checked={archived()}
              onChange={(e) => save(agents(), { archive: e.currentTarget.checked })}
            />{" "}
            Projet archivé : les agents et sous-agents sont arrêtés, ne se réveillent plus et ne peuvent plus rien
            écrire. Tout reste consultable.
          </label>
        </section>
      </div>
    </Modal>
  );
}
