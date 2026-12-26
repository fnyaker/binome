import { For, Show, createResource, createSignal } from "solid-js";

import { api } from "../api";
import { AgentContext, AgentState, FIL } from "../chat";
import { jauge, libelleHandoff, sansMesure } from "../contexte";
import { dateHeure } from "../dates";
import { errorText } from "../dossiers";
import { ProjectSync } from "../sync";
import { Confirmer } from "./Champs";
import { Groupe } from "./Ligne";
import Modal from "./Modal";

/** La jauge du contexte d'un agent, dans la barre latérale : utilisé / max en
 * chiffres, barre remplie en proportion, accent au-delà du seuil. Un clic
 * ouvre le détail (voir docs/contexte.md). */
export function JaugeContexte(props: {
  agentId: string;
  name: string;
  context: AgentContext | null | undefined;
  etat: AgentState | undefined;
  onOpen: () => void;
}) {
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
      <span class="jauge-chiffres mono">{j()?.texte ?? sansMesure(props.etat)}</span>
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
    ({ id }) => api.handoffs(props.projectId, id),
  );
  const [fait, setFait] = createSignal<string | null>(null);
  const commande = (c: string, suite: string) =>
    setFait(props.sync.say(`@${props.name} /${c}`, FIL) ? suite : "Binome ne répond pas : rien n'est parti.");
  const j = () => jauge(context());
  const lus = () => (handoffs.error ? [] : (handoffs() ?? []));
  return (
    <Modal
      title={`Contexte de ${props.name}`}
      onClose={props.onClose}
      pied={
        <>
          <Show when={fait()}>
            <p class="small" role="status">
              {fait()}
            </p>
          </Show>
          <Confirmer
            nom="Vider"
            titre="Vider : repartir d'une session neuve, sans résumé"
            confirme="Vider sans résumé"
            disabled={!context()}
            onOui={() => commande("vider", "Demandé : l'agent repart de zéro à son prochain message.")}
          />
          <button
            class="primaire"
            onClick={() => commande("compacter", "Demandé : le résultat s'affiche dans le fil, et le résumé ci-dessus.")}
            disabled={!context()}
          >
            Compacter
          </button>
        </>
      }
    >
      <div class="contexte-agent">
        <div class="groupe-lignes contexte-mesure">
          <Show when={j()} fallback={<p class="muted">Rien en mémoire : l'agent n'a pas encore travaillé, ou sa session est fermée.</p>}>
            {(m) => (
              <>
                <span class="contexte-chiffres mono">{m().texte}</span>
                <progress aria-label="Part du contexte utilisée" max={1} value={m().part} data-depasse={m().depasse} />
                <span class="ligne-aide">{m().titre}</span>
              </>
            )}
          </Show>
        </div>
        <p class="groupe-aide">
          Le contexte est ce que l'agent garde en tête. « Compacter » en fait un résumé et continue avec lui ; « Vider » repart de
          zéro, sans résumé. Le fil, lui, ne change pas.
        </p>
        <Groupe nu titre="Résumés gardés">
          <Show when={handoffs.error}>
            <p class="error small" role="alert">
              {errorText(handoffs.error)}
            </p>
          </Show>
          <ul class="liste-reglages handoffs" aria-label="Résumés de passation">
            <For each={lus()} fallback={<li class="liste-vide">{handoffs.loading ? "Chargement…" : "Aucun résumé pour l'instant."}</li>}>
              {(h) => (
                <li>
                  <details>
                    <summary>
                      <span class="element-texte">
                        <span>{dateHeure(h.at)}</span>
                        <span class="ligne-aide">{libelleHandoff(h)}</span>
                      </span>
                    </summary>
                    <pre class="handoff-texte">{h.text}</pre>
                  </details>
                </li>
              )}
            </For>
          </ul>
        </Groupe>
      </div>
    </Modal>
  );
}
