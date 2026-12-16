import { For, Show, createResource, onCleanup } from "solid-js";

import { DetectedAgent, api } from "../api";

const STATUS: Record<DetectedAgent["status"]["state"], string> = {
  detected: "Détecté",
  connecting: "Connexion…",
  ready: "Connecté",
  failed: "Injoignable",
};

/** Agents et modèles locaux trouvés sur le PC, avec l'état de leur connexion. */
export default function AgentsPanel(props: { compact?: boolean }) {
  const [data, { refetch }] = createResource(api.agents);

  // Rafraîchit vite tant qu'une détection ou une connexion est en cours.
  let timer: number | undefined;
  const schedule = () => {
    const d = data();
    const busy = !d || d.scanning || d.agents.some((a) => a.status.state === "connecting");
    timer = window.setTimeout(async () => {
      await refetch();
      schedule();
    }, busy ? 1500 : 15000);
  };
  schedule();
  onCleanup(() => window.clearTimeout(timer));

  const rescan = async () => {
    await api.scanAgents();
    window.clearTimeout(timer);
    await refetch();
    schedule();
  };
  const reconnect = async (id: string) => {
    await api.connectAgent(id);
    await refetch();
  };

  return (
    <div class="agents" classList={{ compact: props.compact }}>
      <Show when={data()} fallback={<p class="muted small">Recherche des agents…</p>}>
        {(d) => (
          <>
            <ul>
              <For
                each={d().agents}
                fallback={
                  <li class="muted small">
                    {d().scanning ? "Recherche en cours…" : "Aucun agent trouvé sur ce PC."}
                  </li>
                }
              >
                {(a) => (
                  <li class="agent" title={a.status.state === "failed" ? a.status.message : a.path}>
                    <span class={`chip ${a.status.state}`}>{STATUS[a.status.state]}</span>
                    <span class="agent-name">{a.name}</span>
                    <Show when={!props.compact}>
                      <span class="muted small">
                        {a.status.state === "ready" && a.status.handshake.agentVersion
                          ? `v${a.status.handshake.agentVersion}`
                          : (a.version ?? "")}
                      </span>
                    </Show>
                    <Show when={a.status.state === "failed" && a.acp}>
                      <button class="link small" onClick={() => reconnect(a.id)}>
                        Réessayer
                      </button>
                    </Show>
                    <Show when={!props.compact && a.status.state === "failed"}>
                      <span class="error small agent-error">
                        {(a.status as { message: string }).message}
                      </span>
                    </Show>
                  </li>
                )}
              </For>
            </ul>
            <Show when={d().localServers.length > 0}>
              <ul class="local-servers">
                <For each={d().localServers}>
                  {(s) => (
                    <li title={s.models.join(", ")}>
                      <span class="chip ready">Local</span>
                      <span class="agent-name">{s.name}</span>
                      <span class="muted small">
                        {s.models.length} modèle{s.models.length > 1 ? "s" : ""}
                      </span>
                    </li>
                  )}
                </For>
              </ul>
            </Show>
            <button class="link small" disabled={d().scanning} onClick={rescan}>
              {d().scanning ? "Détection en cours…" : "Relancer la détection"}
            </button>
          </>
        )}
      </Show>
    </div>
  );
}
