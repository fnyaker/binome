import { For, Show, createResource, createSignal } from "solid-js";

import { api } from "../api";
import { errorText } from "../dossiers";

/** Sélecteur de dossier servi par le moteur : parcourt le dossier personnel
 * (sans dossiers cachés) et rend le dossier choisi. */
export default function FolderPicker(props: { title: string; onPick: (path: string) => void; onCancel: () => void }) {
  // `undefined` : le dossier personnel.
  const [path, setPath] = createSignal<string | undefined>(undefined);
  const [listing] = createResource(
    () => ({ path: path() }),
    (q) => api.folders(q.path),
  );
  return (
    <div class="folder-picker" role="group" aria-label={props.title}>
      <Show when={!listing.error} fallback={<p class="error small">{errorText(listing.error)}</p>}>
        <Show when={listing()} fallback={<p class="muted small">Chargement…</p>}>
          {(l) => (
            <>
              <p class="mono small picker-path">{l().path}</p>
              <ul class="plain picker-list">
                <Show when={l().parent}>
                  {(parent) => (
                    <li>
                      <button class="link" onClick={() => setPath(parent())}>
                        Dossier parent
                      </button>
                    </li>
                  )}
                </Show>
                <For each={l().entries} fallback={<li class="muted small">Aucun sous-dossier.</li>}>
                  {(e) => (
                    <li>
                      <button class="link" onClick={() => setPath(e.path)}>
                        {e.name}
                      </button>
                      <Show when={e.refused}>
                        <span class="muted small"> — refusé</span>
                      </Show>
                    </li>
                  )}
                </For>
              </ul>
              <div class="picker-actions">
                <button onClick={() => props.onPick(l().path)}>Choisir ce dossier</button>
                <button class="link" onClick={props.onCancel}>
                  Annuler
                </button>
              </div>
            </>
          )}
        </Show>
      </Show>
    </div>
  );
}
