import { For, Show, createResource, onCleanup } from "solid-js";

import { Harness, api } from "../api";
import { tr } from "../langues/langue";

const STATUS: Record<Harness["status"]["state"], string> = {
  detected: tr("Détecté"),
  connecting: tr("Connexion…"),
  ready: tr("Connecté"),
  failed: tr("Injoignable"),
};

/** Harness trouvés sur le PC, avec l'état de leur connexion. */
export default function HarnessPanel(props: { onInstaller: () => void }) {
  const [data, { refetch }] = createResource(api.harnesses);

  // Rafraîchit vite tant qu'une détection ou une connexion est en cours.
  let timer: number | undefined;
  const schedule = () => {
    const d = data();
    const busy = !d || d.scanning || d.harnesses.some((a) => a.status.state === "connecting");
    timer = window.setTimeout(async () => {
      await refetch();
      schedule();
    }, busy ? 1500 : 15000);
  };
  schedule();
  onCleanup(() => window.clearTimeout(timer));

  const rescan = async () => {
    await api.scanHarnesses();
    window.clearTimeout(timer);
    await refetch();
    schedule();
  };
  const reconnect = async (id: string) => {
    await api.connectHarness(id);
    await refetch();
  };

  return (
    <div class="agents">
      <Show when={data()} fallback={<p class="muted small">{tr("Recherche des harness…")}</p>}>
        {(d) => (
          <>
            <ul>
              <For
                each={d().harnesses}
                fallback={
                  <li class="muted small">
                    {d().scanning ? tr("Recherche en cours…") : tr("Aucun harness trouvé sur ce PC.")}
                  </li>
                }
              >
                {(a) => (
                  <li class="agent" title={a.status.state === "failed" ? a.status.message : a.path}>
                    <span class={`chip ${a.status.state}`}>{STATUS[a.status.state]}</span>
                    <span class="agent-name">{a.name}</span>
                    <span class="muted small">
                        {a.status.state === "ready" && a.status.handshake.agentVersion
                          ? `v${a.status.handshake.agentVersion}`
                          : (a.version ?? "")}
                      </span>
                    <Show when={a.status.state === "failed" && a.acp}>
                      <button class="link small" onClick={() => reconnect(a.id)}>{tr("Réessayer")}</button>
                    </Show>
                    <Show when={a.status.state === "failed"}>
                      <span class="error small agent-error">
                        {(a.status as { message: string }).message}
                      </span>
                    </Show>
                  </li>
                )}
              </For>
            </ul>
            <button class="link small" disabled={d().scanning} onClick={rescan}>
              {d().scanning ? tr("Détection en cours…") : tr("Relancer la détection")}
            </button>
            <button class="link small" onClick={props.onInstaller}>{tr("Installer un harness…")}</button>
          </>
        )}
      </Show>
    </div>
  );
}
