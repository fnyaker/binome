import { For, Show, createSignal } from "solid-js";

import { type AgentNomme, cibleValide, enAttente, libelleNotifier, optionsNotifier } from "../notifier";
import { ProjectSync } from "../sync";
import Icone from "./Icone";
import { tr } from "../langues/langue";

/** « Notifier l'agent », dans la barre du canevas : le compteur des changements
 * de l'humain en attente et, à plusieurs, le choix de l'agent (docs/notifier.md). */
export default function NotifierAgent(props: { sync: ProjectSync; agents: AgentNomme[] }) {
  const [cible, setCible] = createSignal("");
  const valide = () => cibleValide(cible(), props.agents);
  const n = () => enAttente(props.sync.chat().pending, valide(), props.agents);
  return (
    <Show when={props.agents.length > 0}>
      <div class="notifier" role="group" aria-label={tr("Notifier l'agent des changements")}>
        <button
          class="notify-agent"
          aria-label={libelleNotifier(n())}
          title={
            n() === 0
              ? tr("Rien de neuf : change quelque chose sur le canevas, puis préviens l'agent.")
              : tr("Envoie à l'agent, dans le fil, ce que tu as changé sur le canevas depuis la dernière fois.")
          }
          disabled={n() === 0}
          onClick={() => props.sync.notify(valide())}
        >
          <Icone nom="cloche" taille={16} />
          <span class="notifier-texte">{tr("Notifier l'agent")}</span>
          <Show when={n() > 0}>
            <span class="badge" aria-hidden="true">
              {n()}
            </span>
          </Show>
        </button>
        <Show when={props.agents.length > 1}>
          <select aria-label={tr("Agent à notifier")} value={valide()} onChange={(e) => setCible(e.currentTarget.value)}>
            <For each={optionsNotifier(props.agents)}>{(o) => <option value={o.valeur}>{o.libelle}</option>}</For>
          </select>
        </Show>
      </div>
    </Show>
  );
}
