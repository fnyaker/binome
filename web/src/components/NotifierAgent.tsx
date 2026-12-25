import { For, Show, createSignal } from "solid-js";

import { type AgentNomme, cibleValide, enAttente, libelleNotifier, optionsNotifier } from "../notifier";
import { ProjectSync } from "../sync";

/** Bouton « Notifier l'agent » de la barre du canevas : le compteur des
 * changements de l'humain en attente et le choix de l'agent (docs/notifier.md). */
export default function NotifierAgent(props: { sync: ProjectSync; agents: AgentNomme[] }) {
  const [cible, setCible] = createSignal("");
  const valide = () => cibleValide(cible(), props.agents);
  const n = () => enAttente(props.sync.chat().pending, valide(), props.agents);
  return (
    <Show when={props.agents.length > 0}>
      <div class="notifier" role="group" aria-label="Notifier l'agent des changements">
        <button
          class="notify-agent"
          aria-label={libelleNotifier(n())}
          title={
            n() === 0
              ? "Rien de neuf : change quelque chose sur le canevas, puis préviens l'agent."
              : "Envoie à l'agent, dans le fil, ce que tu as changé sur le canevas depuis la dernière fois."
          }
          disabled={n() === 0}
          onClick={() => props.sync.notify(valide())}
        >
          Notifier l'agent
          <span class="badge" aria-hidden="true">
            {n()}
          </span>
        </button>
        <select aria-label="Agent à notifier" value={valide()} onChange={(e) => setCible(e.currentTarget.value)}>
          <For each={optionsNotifier(props.agents)}>{(o) => <option value={o.valeur}>{o.libelle}</option>}</For>
        </select>
      </div>
    </Show>
  );
}
