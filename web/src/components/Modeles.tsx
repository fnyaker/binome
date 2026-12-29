import { For, Show, onCleanup } from "solid-js";

import { ModelProgress, VoiceModel, api } from "../api";
import { formatSize, modelState } from "../voix";
import { tr } from "../langues/langue";

/** Suit la progression des téléchargements de modèles (SSE) tant que le
 * composant qui l'appelle est affiché. */
export function suivreProgression(onProgress: (p: ModelProgress) => void) {
  const source = new EventSource(api.progressUrl());
  source.onmessage = (e) => onProgress(JSON.parse(e.data) as ModelProgress);
  onCleanup(() => source.close());
}

/** Lignes des modèles : nom, taille, licence, état, et les actions
 * (installer ou reprendre, annuler, supprimer). */
export default function Modeles(props: {
  models: VoiceModel[];
  /** Marque le premier, le meilleur choix par défaut du catalogue. */
  conseille?: boolean;
  onInstall: (id: string) => void;
  onRemove: (id: string) => void;
}) {
  return (
    <ul class="modeles">
      <For each={props.models}>
        {(m, i) => (
          <li class="modele" data-id={m.id} data-state={m.state}>
            <div class="modele-titre">
              <span class="agent-name">{m.name}</span>
              <Show when={props.conseille && i() === 0 && props.models.length > 1}>
                <span class="chip ready">{tr("conseillé")}</span>
              </Show>
              <span class="muted small">
                {formatSize(m.size)} · {m.license}
              </span>
            </div>
            <Show when={m.why}>
              <div class="muted small">{m.why}</div>
            </Show>
            <div class="modele-etat">
              <span class="chip" classList={{ ready: m.state === "installed", failed: m.state === "error" }} role="status">
                {modelState(m)}
              </span>
              <Show when={m.state === "downloading"}>
                <progress aria-label={tr("Téléchargement de {name}", { name: m.name })} max={m.size} value={m.received} />
              </Show>
              <span class="row-actions">
                <Show when={m.source === null && m.state !== "installed" && m.state !== "downloading"}>
                  <button class="petit" aria-label={tr("Installer {name}", { name: m.name })} onClick={() => props.onInstall(m.id)}>
                    {m.state === "absent" ? tr("Installer") : tr("Reprendre")}
                  </button>
                </Show>
                <Show when={m.state === "downloading"}>
                  <button class="petit discret" aria-label={tr("Annuler {name}", { name: m.name })} onClick={() => props.onRemove(m.id)}>{tr("Annuler")}</button>
                </Show>
                <Show when={m.removable && m.state !== "downloading"}>
                  <button class="petit discret" aria-label={tr("Supprimer {name}", { name: m.name })} onClick={() => props.onRemove(m.id)}>{tr("Supprimer")}</button>
                </Show>
              </span>
            </div>
          </li>
        )}
      </For>
    </ul>
  );
}
