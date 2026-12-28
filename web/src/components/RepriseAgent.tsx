import { Show, createSignal } from "solid-js";

import { phrasePause } from "../activite";
import { api } from "../api";
import { type ChatState, cleInstance } from "../chat";
import { errorText } from "../dossiers";
import Icone from "./Icone";

/** Envoie un geste au moteur ; ce qu'il change revient par le fil. */
function creerGeste() {
  const [envoi, setEnvoi] = createSignal(false);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const faire = async (geste: () => Promise<unknown>) => {
    setEnvoi(true);
    setErreur(null);
    try {
      await geste();
    } catch (e) {
      setErreur(errorText(e));
    }
    setEnvoi(false);
  };
  return { envoi, erreur, faire };
}

interface Cible {
  projectId: string;
  agentId: string;
  nom: string;
  /** Le fil dont on montre l'état ; absent : le principal. */
  fil?: string;
}

/** Met un agent en pause, ou l'en sort (docs/pannes.md). */
export function BoutonPause(props: Cible & { pause: boolean }) {
  const g = creerGeste();
  const nom = () => (props.pause ? "Reprendre" : "Mettre en pause");
  return (
    <button
      class="icon"
      title={g.erreur() ?? (props.pause ? "Reprendre" : "Mettre en pause : il finit son tour, puis tes messages l'attendent")}
      aria-label={`${nom()} : ${props.nom}`}
      disabled={g.envoi()}
      onClick={() => g.faire(() => api.pauserAgent(props.projectId, props.agentId, !props.pause))}
    >
      <Icone nom={props.pause ? "lecture" : "pause"} taille={16} />
    </button>
  );
}

/** Ce qu'un agent en pause, ou sur un modèle de secours, a de particulier, et
 * comment revenir à la normale. */
export function RepriseAgent(props: Cible & { chat: Pick<ChatState, "pauses" | "fallbacks" | "agents">; /** Le bouton pause est juste à côté. */ sansBouton?: boolean }) {
  const cle = () => cleInstance(props.agentId, props.fil);
  const pause = () => props.chat.pauses[props.agentId];
  const auTravail = () => !["idle", "error"].includes(props.chat.agents[cle()]?.state ?? "idle");
  const secours = () => props.chat.fallbacks[cle()];
  const g = creerGeste();
  return (
    <>
      <Show when={pause()}>
        {(p) => (<span class="reprise-agent small">
          {phrasePause(p(), auTravail())}{" "}
          <Show when={!props.sansBouton}>
            <button
              class="link small"
              aria-label={`Reprendre maintenant : ${props.nom}`}
              disabled={g.envoi()}
              onClick={() => g.faire(() => api.pauserAgent(props.projectId, props.agentId, false))}
            >
              Reprendre
            </button>
          </Show>
        </span>)}
      </Show>
      <Show when={secours()}>
        {(m) => (
          <span class="reprise-agent small">
            Modèle de secours : {m()}.{" "}
            <button
              class="link small"
              aria-label={`Revenir au premier modèle : ${props.nom}`}
              disabled={g.envoi()}
              onClick={() => g.faire(() => api.premierModele(props.projectId, props.agentId))}
            >
              Revenir au sien
            </button>
          </span>
        )}
      </Show>
      <Show when={g.erreur()}>
        {(e) => (
          <span class="error small" role="alert">
            {e()}
          </span>
        )}
      </Show>
    </>
  );
}
