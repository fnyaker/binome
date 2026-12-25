import { For, Show, createResource, createSignal } from "solid-js";

import { api } from "../api";
import { AgentContext, FIL } from "../chat";
import { jauge, libelleHandoff } from "../contexte";
import { ProjectSync } from "../sync";
import BoutonSur from "./BoutonSur";
import Modal from "./Modal";

/** La jauge du contexte d'un agent, dans la barre latérale : utilisé / max en
 * chiffres, barre remplie en proportion, accent au-delà du seuil. Un clic
 * ouvre le détail (voir docs/contexte.md). */
export function JaugeContexte(props: { agentId: string; name: string; context: AgentContext | null | undefined; onOpen: () => void }) {
  const j = () => jauge(props.context);
  return (
    <button
      class="jauge-contexte"
      data-agent-id={props.agentId}
      data-depasse={j()?.depasse ?? false}
      aria-label={`Contexte de ${props.name}`}
      title={j()?.titre ?? "Rien en mémoire pour l'instant"}
      onClick={props.onOpen}
    >
      <span class="jauge-barre" aria-hidden="true">
        <span class="jauge-rempli" style={{ width: `${(j()?.part ?? 0) * 100}%` }} />
        <Show when={j()?.seuil != null}>
          <span class="jauge-seuil" style={{ left: `${j()!.seuil! * 100}%` }} />
        </Show>
      </span>
      <span class="jauge-chiffres mono">{j()?.texte ?? "pas de session"}</span>
    </button>
  );
}

/** Le détail du contexte d'un agent : mesure, compacter ou vider, et ses
 * résumés de passation à relire. */
export function ContexteDialog(props: { projectId: string; agentId: string; name: string; sync: ProjectSync; onClose: () => void }) {
  const context = () => props.sync.chat().contexts[props.agentId];
  // Relu à chaque changement du contexte : un compactage ajoute un résumé.
  const [handoffs] = createResource(
    () => ({ id: props.agentId, c: context() }),
    ({ id }) => api.handoffs(props.projectId, id).catch(() => []),
  );
  const [fait, setFait] = createSignal<string | null>(null);
  const commande = (c: string, suite: string) =>
    setFait(props.sync.say(`@${props.name} /${c}`, FIL) ? suite : "Binome ne répond pas : rien n'est parti.");
  return (
    <Modal title={`Contexte de ${props.name}`} onClose={props.onClose}>
      <div class="contexte-agent">
        <p class="small">
          {jauge(context())?.titre ?? "Rien en mémoire : l'agent n'a pas encore travaillé, ou sa session est fermée."}
        </p>
        <p class="muted small">
          Le contexte est ce que l'agent garde en tête. « Compacter » en fait un résumé et continue avec lui ; « Vider »
          repart de zéro, sans résumé. Le fil, lui, ne change pas.
        </p>
        <div class="inline-form contexte-actions">
          <button
            onClick={() => commande("compacter", "Demandé : le résultat s'affiche dans le fil, et le résumé ci-dessous.")}
            disabled={!context()}
          >
            Compacter
          </button>
          <BoutonSur
            libelle="Vider"
            confirmer="Vider pour de bon"
            disabled={!context()}
            onConfirme={() => commande("vider", "Demandé : l'agent repart de zéro à son prochain message.")}
          />
        </div>
        <Show when={fait()}>
          <p class="small" role="status">
            {fait()}
          </p>
        </Show>
        <h3>Résumés gardés</h3>
        <ul class="handoffs" aria-label="Résumés de passation">
          <For each={handoffs() ?? []} fallback={<li class="muted small">Aucun résumé pour l'instant.</li>}>
            {(h) => (
              <li>
                <details>
                  <summary>
                    <span class="mono small">{new Date(h.at).toLocaleString("fr-FR")}</span> ·{" "}
                    <span class="small">{libelleHandoff(h)}</span>
                  </summary>
                  <pre class="handoff-texte">{h.text}</pre>
                </details>
              </li>
            )}
          </For>
        </ul>
      </div>
    </Modal>
  );
}
