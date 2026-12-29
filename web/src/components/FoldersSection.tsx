import { For, Index, Show, createMemo, createSignal } from "solid-js";

import { ExtraFolder } from "../api";
import { addFolder, folderNameError, removeFolder, renameFolder, rightLabel, setFolderWrite } from "../dossiers";
import { majuscule } from "../heritage";
import FolderPicker from "./FolderPicker";
import Icone from "./Icone";
import { Groupe } from "./Ligne";
import { tr } from "../langues/langue";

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
      <Groupe
        nu
        titre={tr("Dossiers partagés")}
        aide={
          props.onPc
            ? undefined
            : tr("En lecture seule, sauf si « Écriture » est coché. Dans un conteneur, chacun est monté sur /dossiers/nom.")
        }
        action={
          <Show when={!picking()}>
            <button class="petit" onClick={() => setPicking(true)}>
              <Icone nom="plus" taille={16} />
              {tr("Ajouter un dossier")}
            </button>
          </Show>
        }
      >
        <Show when={props.onPc}>
          <p class="groupe-avertissement" role="note">{tr("Les agents tournent sur le PC, sans conteneur : rien ne leur impose ces droits, ils en reçoivent seulement la consigne.")}</p>
        </Show>
        <Show when={picking()}>
          <FolderPicker
            title={tr("Choisir un dossier à partager")}
            onPick={(path) => {
              setPicking(false);
              change(addFolder(props.folders, path));
            }}
            onCancel={() => setPicking(false)}
          />
        </Show>
        <Show when={error()}>
          <p class="error small" role="alert">
            {error()}
          </p>
        </Show>
        <ul class="liste-reglages">
          <For each={props.inherited ?? []}>
            {(h) => (
              <li class="herite" classList={{ remplace: h.replaced }} data-dossier={h.folder.name}>
                <div class="element-texte">
                  <span class="element-nom">{h.folder.name}</span>
                  <span class="mono small muted chemin">{h.folder.path}</span>
                </div>
                <span class="small muted">{majuscule(rightLabel(h.folder.write))}</span>
                <span class="etat-herite">{h.replaced ? tr("Remplacé par le projet") : tr("Hérité de l'application")}</span>
              </li>
            )}
          </For>
          {/* Par rang : les réglages relus du moteur ne recréent pas la ligne, ni
              le nom en cours de frappe (un nom inchangé n'est pas réécrit). */}
          <Index each={props.folders}>
            {(folder, i) => {
              const nom = createMemo(() => folder().name);
              return (
                <li data-dossier={nom()}>
                  <div class="element-texte">
                    <input
                      aria-label={tr("Nom du dossier {nom}", { nom: nom() })}
                      value={nom()}
                      onChange={(e) => rename(i, e.currentTarget.value)}
                    />
                    <span class="mono small muted chemin">{folder().path}</span>
                  </div>
                  <label class="element-case">
                    <input
                      type="checkbox"
                      aria-label={tr("{nom} en écriture", { nom: nom() })}
                      checked={folder().write}
                      onChange={(e) => change(setFolderWrite(props.folders, i, e.currentTarget.checked))}
                    />
                    {tr("Écriture")}
                  </label>
                  <button
                    class="petit discret"
                    title={tr("Retirer {nom}", { nom: nom() })}
                    aria-label={tr("Retirer {nom}", { nom: nom() })}
                    onClick={() => change(removeFolder(props.folders, i))}
                  >{tr("Retirer")}</button>
                </li>
              );
            }}
          </Index>
          <Show when={empty()}>
            <li class="liste-vide">{tr("Aucun dossier partagé.")}</li>
          </Show>
        </ul>
      </Groupe>
    </section>
  );
}
