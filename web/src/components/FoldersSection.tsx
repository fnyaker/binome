import { For, Show, createSignal } from "solid-js";

import { ExtraFolder } from "../api";
import { addFolder, folderNameError, removeFolder, renameFolder, rightLabel, setFolderWrite } from "../dossiers";
import FolderPicker from "./FolderPicker";

/** Rubrique « Dossiers » des réglages et des réglages du projet : les
 * dossiers du PC partagés avec les agents. `onChange` reçoit la nouvelle
 * liste (et le renommage éventuel) et rend l'erreur du moteur, ou `null`. */
export default function FoldersSection(props: {
  folders: ExtraFolder[];
  /** Dossiers des réglages, vus d'un projet. */
  inherited?: { folder: ExtraFolder; replaced: boolean }[];
  /** Les agents tournent sur le PC, sans conteneur : rien n'est imposé. */
  onPc: boolean;
  onChange: (list: ExtraFolder[], renamed?: { from: string; to: string }) => Promise<string | null>;
}) {
  const [picking, setPicking] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const change = async (list: ExtraFolder[], renamed?: { from: string; to: string }) => {
    setError(await props.onChange(list, renamed));
  };
  const rename = (i: number, name: string) => {
    const problem = folderNameError(props.folders, i, name);
    if (problem) return setError(problem);
    change(renameFolder(props.folders, i, name), { from: props.folders[i].name, to: name.trim() });
  };
  const empty = () => props.folders.length === 0 && (props.inherited ?? []).length === 0;
  return (
    <section class="folders">
      <h3>Dossiers</h3>
      <p class="muted small">
        Dossiers de ce PC partagés avec les agents, en lecture seule sauf si « écriture » est cochée. Dans un
        conteneur, chacun est monté sur /dossiers/nom.
      </p>
      <Show when={props.onPc}>
        <p class="small folders-warning" role="note">
          Les agents tournent sur le PC, sans conteneur : ces droits ne sont pas imposés. L'agent reçoit seulement
          les chemins, avec la consigne de les respecter.
        </p>
      </Show>
      <table class="agents-table folders-table">
        <thead>
          <tr>
            <th>Nom</th>
            <th>Chemin</th>
            <th>Écriture</th>
            <th />
          </tr>
        </thead>
        <tbody>
          <For each={props.inherited ?? []}>
            {(h) => (
              <tr classList={{ disabled: h.replaced }}>
                <td>{h.folder.name}</td>
                <td class="mono small">{h.folder.path}</td>
                <td class="small">{rightLabel(h.folder.write)}</td>
                <td class="row-actions">
                  <span class="chip">{h.replaced ? "remplacé par le projet" : "hérité des réglages"}</span>
                </td>
              </tr>
            )}
          </For>
          <For each={props.folders}>
            {(folder, i) => (
              <tr>
                <td>
                  <input
                    class="agent-name-input"
                    aria-label={`Nom du dossier ${folder.name}`}
                    value={folder.name}
                    onChange={(e) => rename(i(), e.currentTarget.value)}
                  />
                </td>
                <td class="mono small">{folder.path}</td>
                <td>
                  <input
                    type="checkbox"
                    aria-label={`${folder.name} en écriture`}
                    checked={folder.write}
                    onChange={(e) => change(setFolderWrite(props.folders, i(), e.currentTarget.checked))}
                  />
                </td>
                <td class="row-actions">
                  <button class="icon" title={`Retirer ${folder.name}`} onClick={() => change(removeFolder(props.folders, i()))}>
                    ×
                  </button>
                </td>
              </tr>
            )}
          </For>
          <Show when={empty()}>
            <tr>
              <td colSpan={4} class="muted small">
                Aucun dossier partagé.
              </td>
            </tr>
          </Show>
        </tbody>
      </table>
      <Show when={error()}>
        <p class="error small" role="alert">
          {error()}
        </p>
      </Show>
      <Show
        when={picking()}
        fallback={
          <div class="inline-form">
            <button onClick={() => setPicking(true)}>Ajouter un dossier</button>
          </div>
        }
      >
        <FolderPicker
          title="Choisir un dossier à partager"
          onPick={(path) => {
            setPicking(false);
            change(addFolder(props.folders, path));
          }}
          onCancel={() => setPicking(false)}
        />
      </Show>
    </section>
  );
}
