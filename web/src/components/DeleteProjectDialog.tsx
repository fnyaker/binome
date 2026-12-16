import { Show, createSignal } from "solid-js";

import { ProjectInfo, api } from "../api";
import { confirmsDelete, deletePhrase } from "../settings";
import Modal from "./Modal";

/** Suppression d'un projet : il faut taper la phrase affichée. */
export default function DeleteProjectDialog(props: { project: ProjectInfo; onDeleted: () => void; onClose: () => void }) {
  const [typed, setTyped] = createSignal("");
  const [error, setError] = createSignal<string | null>(null);
  const ok = () => confirmsDelete(props.project.name, typed());

  const submit = async (e: Event) => {
    e.preventDefault();
    if (!ok()) return;
    try {
      await api.deleteProject(props.project.id, typed());
      props.onDeleted();
    } catch (err) {
      setError(String(err));
    }
  };

  return (
    <Modal title={`Supprimer « ${props.project.name} »`} onClose={props.onClose}>
      <form class="delete-project" onSubmit={submit}>
        <p>
          Le projet part à la corbeille et sera effacé dans 30 jours. Pour confirmer, tape{" "}
          <strong class="phrase">{deletePhrase(props.project.name)}</strong>
        </p>
        <input
          aria-label="Phrase de confirmation"
          autofocus
          value={typed()}
          onInput={(e) => setTyped(e.currentTarget.value)}
        />
        <Show when={error()}>
          <p class="error small">{error()}</p>
        </Show>
        <div class="actions">
          <button type="button" onClick={props.onClose}>
            Annuler
          </button>
          <button type="submit" class="danger" disabled={!ok()}>
            Supprimer le projet
          </button>
        </div>
      </form>
    </Modal>
  );
}
