import { For, Show, createSignal } from "solid-js";

import { ProjectInfo, api } from "../api";
import { errorText } from "../dossiers";
import { confirmsDelete, deletePhrase } from "../settings";
import Modal from "./Modal";

import "../reglages.css";
import { fragments, tr } from "../langues/langue";

/** Suppression d'un projet : il faut taper la phrase affichée. */
export default function DeleteProjectDialog(props: { project: ProjectInfo; onDeleted: () => void; onClose: () => void }) {
  const [typed, setTyped] = createSignal("");
  const [enCours, setEnCours] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const ok = () => confirmsDelete(props.project.name, typed());

  const submit = async (e: Event) => {
    e.preventDefault();
    if (!ok() || enCours()) return;
    setError(null);
    setEnCours(true);
    try {
      await api.deleteProject(props.project.id, typed());
      props.onDeleted();
    } catch (err) {
      setError(errorText(err));
    }
    setEnCours(false);
  };

  return (
    <Modal
      title={tr("Supprimer « {name} »", { name: props.project.name })}
      onClose={props.onClose}
      pied={
        <>
          <button type="button" onClick={props.onClose}>{tr("Annuler")}</button>
          <button type="submit" form="supprimer-projet" class="danger" disabled={!ok() || enCours()}>{tr("Supprimer le projet")}</button>
        </>
      }
    >
      <form id="supprimer-projet" class="delete-project" onSubmit={submit}>
        <p>{tr("Le projet part à la corbeille. Il est effacé pour de bon dans 30 jours.")}</p>
        <Show when={props.project.secrets?.length}>
          <p>{tr("Les valeurs de ses secrets restent d'ici là dans le trousseau de ce PC, et s'effacent avec lui.")}</p>
        </Show>
        <label for="phrase-suppression">
          <For each={fragments(tr("Pour confirmer, tape <phrase>{phrase}</phrase>", { phrase: deletePhrase(props.project.name) }))}>
            {(f) => (f.balise ? <strong class="phrase">{f.texte}</strong> : f.texte)}
          </For>
        </label>
        <input
          id="phrase-suppression"
          aria-label={tr("Phrase de confirmation")}
          autocomplete="off"
          spellcheck={false}
          autofocus
          value={typed()}
          onInput={(e) => setTyped(e.currentTarget.value)}
        />
        <Show when={error()}>
          <p class="error small" role="alert">
            {error()}
          </p>
        </Show>
      </form>
    </Modal>
  );
}
