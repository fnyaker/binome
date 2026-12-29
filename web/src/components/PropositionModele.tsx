import { For, Show, createResource, createSignal } from "solid-js";

import { type VoiceStatus, api } from "../api";
import { errorText } from "../dossiers";
import { applyProgress, empechement, modelesDeLecture, proposals, toolHint } from "../voix";
import Icone from "./Icone";
import Modeles, { suivreProgression } from "./Modeles";
import { tr } from "../langues/langue";

/** « Il manque un modèle » : l'installer en un clic, avec la progression, ou
 * dicter avec l'outil du PC (docs/voix.md). `onPret` : le micro peut servir. */
export default function PropositionModele(props: {
  projectId: string;
  /** Ce que l'humain voulait faire. */
  but: "dicter" | "converser" | "lire";
  onPret: () => void;
  onFermer: () => void;
  /** Donne le focus au champ, où écrit l'outil du PC. */
  onFocus?: () => void;
}) {
  const lire = () => props.but === "lire";
  const pret = (n: VoiceStatus) => (lire() ? n.voices.length > 0 : n.action.kind === "record");
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [etat, { mutate, refetch }] = createResource(() =>
    api.voix(props.projectId).catch((e) => {
      setErreur(errorText(e));
      return undefined;
    }),
  );
  suivreProgression((p) => {
    const st = etat();
    if (st) mutate({ ...st, models: applyProgress(st.models, p) });
    if (p.state === "installed")
      void Promise.resolve(refetch()).then((n) => n && pret(n) && props.onPret());
  });
  const agir = (f: () => Promise<unknown>) => {
    setErreur(null);
    void f().catch((e) => setErreur(errorText(e)));
  };
  const modeles = () => (lire() ? modelesDeLecture(etat()?.models ?? []) : proposals(etat()?.models ?? [], etat()?.settings.model));
  const parOutil = () => !lire() && etat()?.settings.engine === "tool";
  /** Rien à installer : aucun modèle ne marcherait sur ce PC. */
  const impossible = () => etat() !== undefined && !parOutil() && modeles().length === 0;
  const raison = () => empechement(etat()?.models ?? [], lire() ? "lecture" : "transcription") ?? tr("Ce Binome n'a pas de modèle pour cela");
  const nom = () => {
    if (impossible()) return lire() ? tr("Lecture à voix haute impossible") : tr("Dictée impossible");
    return lire() ? tr("Installer une voix") : tr("Installer un modèle de transcription");
  };
  const titre = () => {
    if (impossible()) return lire() ? tr("Ce PC ne peut pas encore lire à voix haute") : tr("Ce PC ne peut pas encore transcrire ta voix");
    return lire() ? tr("Pour lire à voix haute, il manque une voix") : tr("Pour {but}, il manque un modèle", { but: props.but });
  };
  /** Le modèle choisi dans les réglages, s'il n'est pas prêt. */
  const choisi = () => etat()?.models.find((m) => m.id === etat()!.settings.model);
  const outils = () => (props.onFocus ? (etat()?.tools ?? []).filter((t) => t.working) : []);

  return (
    <div
      class="micro-proposition"
      role="dialog"
      aria-label={nom()}
      onKeyDown={(e) => e.key === "Escape" && props.onFermer()}
    >
      <div class="proposition-tete">
        <h3>{titre()}</h3>
        <button class="icon" title={tr("Fermer")} onClick={props.onFermer}>
          <Icone nom="fermer" />
        </button>
      </div>
      <Show
        when={!impossible()}
        fallback={
          <>
            <p class="error small" role="alert">
              {raison()}.
            </p>
            <p class="small">
              {tr("Ensuite, relance Binome et reviens ici.")}
              {lire() && ` ${tr("Une voix Piper ou un serveur Kokoro de ce PC servent aussi : « Chercher des voix », dans Réglages, Voix.")}`}
            </p>
          </>
        }
      >
        <p class="small">
          <Show
            when={!parOutil()}
            fallback={tr("Les réglages demandent l'outil de dictée du PC, et aucun ne marche. Répare-le, ou choisis « par Binome » dans Réglages, Voix.")}
          >
            <Show
              when={!lire() && choisi()}
              fallback={lire() ? tr("Elle se télécharge une fois ; les messages se lisent ensuite sur ce PC, sans Internet.") : tr("Il se télécharge une fois ; ta voix reste ensuite sur ce PC.")}
            >
              {(m) => <>{tr("Les réglages demandent {name}, qui n'est pas prêt. Installe-le, ou choisis-en un autre dans Réglages, Voix.", { name: m().name })}</>}
            </Show>
          </Show>
        </p>
        <Show when={etat() && !parOutil()}>
          <Modeles
            models={modeles()}
            conseille
            onInstall={(id) => agir(() => api.installModel(id))}
            onRemove={(id) => agir(() => api.removeModel(id))}
          />
        </Show>
      </Show>
      <Show when={erreur()}>
        <p class="error small" role="alert">
          {erreur()}
        </p>
      </Show>
      <Show when={outils().length > 0}>
        <p class="small">{tr("Ou dicte avec un outil déjà sur ce PC :")}</p>
        <ul class="outils-voix">
          <For each={outils()}>
            {(t) => (
              <li class="small">
                <span class="muted">{toolHint(t)}</span>{" "}
                <Show when={t.controllable}>
                  <button
                    class="link small"
                    onClick={() => {
                      props.onFocus!();
                      agir(() => api.toggleTool(t.id));
                    }}
                  >{tr("Dicter avec {name}", { name: t.name })}</button>
                </Show>
              </li>
            )}
          </For>
        </ul>
      </Show>
    </div>
  );
}
