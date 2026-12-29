import { For, Show, createResource, createSignal } from "solid-js";

import { api } from "../api";
import { errorText } from "../dossiers";
import Icone from "./Icone";

import "../reglages.css";
import { tr } from "../langues/langue";

/** Sélecteur de dossier servi par le moteur : parcourt le dossier personnel
 * (sans dossiers cachés) et rend le dossier choisi. */
export default function FolderPicker(props: { title: string; onPick: (path: string) => void; onCancel: () => void }) {
  // `undefined` : le dossier personnel.
  const [path, setPath] = createSignal<string | undefined>(undefined);
  const [listing, { refetch }] = createResource(
    () => ({ path: path() }),
    (q) => api.folders(q.path),
  );
  // Lire une ressource en échec relance son erreur.
  const lu = () => (listing.error ? undefined : listing());
  return (
    <div class="folder-picker" role="group" aria-label={props.title}>
      <Show when={listing.error}>
        <p class="error small" role="alert">
          {errorText(listing.error)}
        </p>
      </Show>
      <Show when={lu()} fallback={<Show when={!listing.error}>{<p class="muted small">{tr("Chargement…")}</p>}</Show>}>
        {(l) => (
          <>
            <p class="mono small picker-path">{l().path}</p>
            <ul class="picker-list" aria-busy={listing.loading}>
              <Show when={l().parent}>
                {(parent) => (
                  <li>
                    <button onClick={() => setPath(parent())}>
                      <Icone nom="retour" taille={16} />
                      {tr("Dossier parent")}
                    </button>
                  </li>
                )}
              </Show>
              <For each={l().entries} fallback={<li class="muted small">{tr("Aucun sous-dossier.")}</li>}>
                {(e) => (
                  <li>
                    <button title={e.refused ?? undefined} onClick={() => setPath(e.path)}>
                      <Icone nom="dossier" taille={16} />
                      {e.name}
                      <Show when={e.refused}>
                        <span class="muted small">{" "}{tr("— refusé")}</span>
                      </Show>
                    </button>
                  </li>
                )}
              </For>
            </ul>
            <Show when={l().refused}>
              {/* Au dossier personnel, on n'a encore rien choisi : ce n'est pas une erreur. */}
              <p class="muted small">{l().parent ? `${l().refused}.` : tr("Ouvre le dossier à choisir.")}</p>
            </Show>
          </>
        )}
      </Show>
      <div class="picker-actions">
        <button onClick={props.onCancel}>{tr("Annuler")}</button>
        <Show
          when={lu()}
          fallback={
            <Show when={listing.error}>
              <button onClick={() => (path() === undefined ? refetch() : setPath(undefined))}>
                {path() === undefined ? tr("Réessayer") : tr("Revenir au dossier personnel")}
              </button>
            </Show>
          }
        >
          {(l) => (
            <button class="primaire" disabled={!!l().refused} onClick={() => props.onPick(l().path)}>{tr("Choisir ce dossier")}</button>
          )}
        </Show>
      </div>
    </div>
  );
}
