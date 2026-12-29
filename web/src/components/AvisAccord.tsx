import { Show, createMemo, createSignal } from "solid-js";

import type { ProjectAgent } from "../api";
import type { Permission } from "../chat";
import { ditDemande } from "../permissions";
import type { ProjectSync } from "../sync";
import { PermissionCard } from "./ChatPanel";
import { tr } from "../langues/langue";

/** La plus ancienne demande d'accord, rappelée dans le canevas : y répondre
 * ici ou dans le fil, c'est la même demande (docs/securite.md § 2). */
export default function AvisAccord(props: { sync: ProjectSync; agents: ProjectAgent[]; onVoir: (p: Permission) => void }) {
  const demandes = () => props.sync.chat().permissions;
  const premiere = createMemo(() => demandes()[0]);
  // La demande dépliée ; la suivante arrive repliée : un second clic au même
  // endroit n'accorde rien.
  const [depliee, setDepliee] = createSignal<string | null>(null);
  return (
    <Show when={premiere()}>
      {(p) => (
        <div class="avis-accord">
          <p class="avis small" role="status">
            <span title={p().title}>{ditDemande(demandes(), props.agents)}</span>
            <button
              class="small"
              aria-expanded={depliee() === p().requestId}
              onClick={() => setDepliee((d) => (d === p().requestId ? null : p().requestId))}
            >
              {depliee() === p().requestId ? tr("Replier") : tr("Répondre")}
            </button>
            <button class="small" onClick={() => props.onVoir(p())}>{tr("Voir dans le fil")}</button>
          </p>
          <Show when={depliee() === p().requestId}>
            <PermissionCard permission={p()} sync={props.sync} />
          </Show>
        </div>
      )}
    </Show>
  );
}
