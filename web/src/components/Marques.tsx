// Au-dessus d'un élément du canevas : qui l'a choisi, et quel agent y travaille
// (docs/reperes.md § 4).

import { For, Show, createEffect, createMemo, createSignal, onCleanup } from "solid-js";

import { enCeMoment } from "../activite";
import { actorColor } from "../api";
import { type Lieu, lieuDe } from "../lieux";
import type { AgentNomme } from "../notifier";
import type { ProjectSync } from "../sync";
import { tr } from "../langues/langue";

export default function Marques(props: { remote?: { id: string; name: string }; agents: AgentNomme[] }) {
  return (
    <Show when={props.remote || props.agents.length > 0}>
      <span class="marques-element">
        <Show when={props.remote}>
          {(r) => (
            <span class="remote-tag">
              <span class="dot" aria-hidden="true" style={{ background: actorColor(r().id) }} />
              {r().name}
            </span>
          )}
        </Show>
        <For each={props.agents}>
          {(a) => (
            <span class="remote-tag au-travail" title={tr("{name} travaille ici", { name: a.name })}>
              <span class="battement" aria-hidden="true" style={{ background: actorColor(a.id) }} />
              {a.name}
            </span>
          )}
        </For>
      </span>
    </Show>
  );
}

const AUCUN: AgentNomme[] = [];

/** Les agents au travail, par élément du canevas ouvert. Un agent se place à sa
 * première écriture, et s'en va quand son tour finit. */
export function creerLieux(sync: ProjectSync, agents: () => AgentNomme[], canevas: () => string) {
  const [lieux, setLieux] = createSignal<Record<string, Lieu>>({});
  // Le fil change à chaque mot qui s'écrit ; ceux qui travaillent, rarement.
  const actifs = createMemo(
    () =>
      enCeMoment(agents(), sync.chat())
        .filter((a) => a.actif)
        .map((a) => a.id),
    [],
    { equals: (a, b) => a.join() === b.join() },
  );
  onCleanup(
    sync.surEcritures((e) => {
      if (!actifs().includes(e.actor.id)) return;
      const element = sync.touches([e]).findLast((id) => sync.state.elements[id]);
      if (element) setLieux((l) => ({ ...l, [e.actor.id]: { element, canevas: sync.state.elements[element].canvas } }));
    }),
  );
  createEffect(() => {
    const l = actifs();
    setLieux((avant) => Object.fromEntries(Object.entries(avant).filter(([id]) => l.includes(id))));
  });
  const places = createMemo(() => {
    const m = new Map<string, AgentNomme[]>();
    for (const a of agents()) {
      const l = lieux()[a.id];
      const id = l && lieuDe(sync.state, l, canevas());
      if (id) m.set(id, [...(m.get(id) ?? []), a]);
    }
    return m;
  });
  return (id: string) => places().get(id) ?? AUCUN;
}
