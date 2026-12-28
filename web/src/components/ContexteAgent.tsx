import { For, Show, createResource, createSignal } from "solid-js";

import { type Handoff, api } from "../api";
import { AgentContext, AgentState, FIL, cleInstance } from "../chat";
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
export function ContexteDialog(props: { projectId: string; agentId: string; name: string; /** Celui dont on montre le contexte. */ fil: string; sync: ProjectSync; onClose: () => void }) {
  const context = () => props.sync.chat().contexts[cleInstance(props.agentId, props.fil)];
  const ou = () => (props.fil === FIL ? null : props.sync.chat().channels.find((c) => c.id === props.fil)?.name);
  // Relu à chaque changement du contexte : un compactage ajoute un résumé.
  const [handoffs] = createResource(
    () => ({ id: props.agentId, c: context() }),
    ({ id }) => api.handoffs(props.projectId, id),
  );
  const [fait, setFait] = createSignal<string | null>(null);
  const commande = (c: string, suite: string) =>
    setFait(props.sync.say(`@${props.name} /${c}`, props.fil) ? suite : "Binome ne répond pas : rien n'est parti.");
  // Un geste envoyé par l'API : son résultat, ou le refus du moteur.
  const geste = async (g: Promise<unknown>, suite: (r: unknown) => string) => {
    try {
      setFait(suite(await g));
    } catch (e) {
      setFait(errorText(e));
    }
  };
  const repartir = (h: Handoff, nouveau: boolean) =>
    geste(api.repartir(props.projectId, h.id, nouveau, props.fil), (r) => `${(r as { agent: string }).agent} repartira d'ici à son prochain message.`);
  const j = () => jauge(context());
  const lus = () => (handoffs.error ? [] : (handoffs() ?? []));
  return (
    <Modal
      title={`Contexte de ${props.name}${ou() ? ` dans « ${ou()} »` : ""}`}
      onClose={props.onClose}
      pied={
        <>
          <Show when={fait()}>
            <p class="pied-etat small" role="status">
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
            title="L'agent écrit un résumé de son travail, et continue. Tu pourras en repartir, ou en faire un autre agent."
            onClick={() => geste(api.instantane(props.projectId, props.agentId, props.fil), () => "Demandé : l'instantané s'ajoute à la liste ci-dessus.")}
            disabled={!context()}
          >
            Prendre un instantané
          </button>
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
          zéro, sans résumé. Un instantané garde le résumé sans rien changer, pour en repartir plus tard. Le fil, lui, ne change pas.
        </p>
        <Groupe nu titre="Résumés gardés">
          <Show when={handoffs.error}>
            <p class="error small" role="alert">
              {errorText(handoffs.error)}
            </p>
          </Show>
          <ul class="liste-reglages handoffs" aria-label="Résumés de passation">
            <For each={lus().map((x) => x.id)} fallback={<li class="liste-vide">{handoffs.loading ? "Chargement…" : "Aucun résumé pour l'instant."}</li>}>
              {(id) => {
                // Par id : relire la liste ne referme pas un résumé ouvert.
                const h = lus().find((x) => x.id === id)!;
                return (
                  <li>
                  <details>
                    <summary>
                      <span class="element-texte">
                        <span>{dateHeure(h.at)}</span>
                        <span class="ligne-aide">{libelleHandoff(h)}</span>
                      </span>
                    </summary>
                    <pre class="handoff-texte">{h.text}</pre>
                    <div class="element-actions">
                      <button class="petit" onClick={() => repartir(h, true)}>
                        En faire un nouvel agent
                      </button>
                      <Confirmer
                        nom="Repartir d'ici"
                        titre="Repartir d'ici : l'agent oublie ce qu'il a fait depuis"
                        confirme="Oublier la suite et repartir"
                        onOui={() => repartir(h, false)}
                      />
                    </div>
                  </details>
                </li>
                );
              }}
            </For>
          </ul>
        </Groupe>
      </div>
    </Modal>
  );
}
