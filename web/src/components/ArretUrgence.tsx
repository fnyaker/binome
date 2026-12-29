import { Show, createResource, createSignal, onCleanup, onMount } from "solid-js";

import { offrir } from "../actions";
import { Settings, api } from "../api";
import { etroite } from "../ecran";
import { DEFAULT_SHORTCUT, REGLAGES_CHANGES, matchesShortcut, stopSummary } from "../securite";
import Icone from "./Icone";
import { tr } from "../langues/langue";

/** Arrêt d'urgence, toujours visible : dans un projet, il arrête ses agents,
 * sous-agents et conteneurs ; sur la liste des projets, ou avec « Toute
 * l'application », tout Binome. Le raccourci des réglages fait de même.
 * Dans un projet, il est au pied de la barre latérale ; sur téléphone, le
 * bouton seul reste en bas, et la suite ne vient qu'avec le compte rendu. */
export default function ArretUrgence(props: { projectId: string | null }) {
  const [settings, { mutate }] = createResource(api.settings);
  const [report, setReport] = createSignal<string | null>(null);
  const [busy, setBusy] = createSignal(false);
  const shortcut = () => settings()?.emergencyShortcut ?? DEFAULT_SHORTCUT;

  const stop = async (project: string | null) => {
    setBusy(true);
    try {
      setReport(stopSummary(await api.emergencyStop(project ?? undefined)));
    } catch (e) {
      setReport(tr("Arrêt impossible : {erreur}", { erreur: e instanceof Error ? e.message : String(e) }));
    } finally {
      setBusy(false);
    }
  };

  offrir({ gestes: { arret: { si: () => !busy(), agir: () => void stop(props.projectId) } } });

  const onKey = (e: KeyboardEvent) => {
    if (!matchesShortcut(e, shortcut())) return;
    e.preventDefault();
    stop(props.projectId);
  };
  const onSettings = (e: Event) => mutate((e as CustomEvent<Settings>).detail);
  onMount(() => {
    window.addEventListener("keydown", onKey, true);
    window.addEventListener(REGLAGES_CHANGES, onSettings);
  });
  onCleanup(() => {
    window.removeEventListener("keydown", onKey, true);
    window.removeEventListener(REGLAGES_CHANGES, onSettings);
  });

  return (
    <div class="emergency" classList={{ "dans-projet": !!props.projectId }} role="region" aria-label={tr("Arrêt d'urgence")}>
      <button
        class="emergency-stop"
        aria-label={tr("Arrêt d'urgence")}
        aria-keyshortcuts={shortcut().replace(/Ctrl/, "Control")}
        title={
          props.projectId
            ? tr("Arrête tous les agents, sous-agents et conteneurs du projet ({raccourci})", { raccourci: shortcut() })
            : tr("Arrête tous les agents, sous-agents et conteneurs de l'application ({raccourci})", { raccourci: shortcut() })
        }
        disabled={busy()}
        onClick={() => stop(props.projectId)}
      >
        <Icone nom="arret" />
        {etroite() && props.projectId ? tr("Arrêt") : tr("Arrêt d'urgence")}
      </button>
      <div class="emergency-suite" classList={{ ouverte: !!report() }}>
        <Show when={props.projectId}>
          <button
            class="ghost small emergency-all"
            aria-label={tr("Toute l'application")}
            title={tr("Arrête les agents de toute l'application")}
            disabled={busy()}
            onClick={() => stop(null)}
          >
            {etroite() ? tr("Toute l'application") : tr("Tout")}
          </button>
        </Show>
        <Show when={report()}>
          <div class="emergency-compte">
            <span class="small emergency-report" role="status">
              {report()}
            </span>
            <button class="icon" aria-label={tr("Fermer le compte rendu")} onClick={() => setReport(null)}>
              <Icone nom="fermer" />
            </button>
          </div>
        </Show>
      </div>
    </div>
  );
}
