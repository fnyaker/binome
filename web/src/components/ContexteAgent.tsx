import { For, Show, createResource } from "solid-js";

import { api } from "../api";
import { AgentContext, FIL } from "../chat";
import { jauge, libelleHandoff } from "../contexte";
import { dateHeure } from "../dates";
import { errorText } from "../dossiers";
import { ProjectSync } from "../sync";
import { Confirmer } from "./Champs";
import { Groupe } from "./Ligne";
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
      title={j()?.titre ?? "Pas de session ouverte"}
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
    ({ id }) => api.handoffs(props.projectId, id),
  );
  const commande = (c: string) => props.sync.say(`@${props.name} /${c}`, FIL);
  const j = () => jauge(context());
  const lus = () => (handoffs.error ? [] : (handoffs() ?? []));
  return (
    <Modal
      title={`Contexte de ${props.name}`}
      onClose={props.onClose}
      pied={
        <>
          <Confirmer
            nom="Vider"
            titre="Vider : repartir d'une session neuve, sans résumé"
            confirme="Vider sans résumé"
            disabled={!context()}
            onOui={() => commande("vider")}
          />
          <button class="primaire" onClick={() => commande("compacter")} disabled={!context()}>
            Compacter
          </button>
        </>
      }
    >
      <div class="contexte-agent">
        <div class="groupe-lignes contexte-mesure">
          <Show when={j()} fallback={<p class="muted">Pas de session ouverte : le contexte est vide.</p>}>
            {(m) => (
              <>
                <span class="contexte-chiffres mono">{m().texte}</span>
                <progress aria-label="Part du contexte utilisée" max={1} value={m().part} data-depasse={m().depasse} />
                <span class="ligne-aide">{m().titre}</span>
              </>
            )}
          </Show>
        </div>
        <Groupe nu titre="Résumés de passation">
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
