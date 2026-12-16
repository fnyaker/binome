import { For, Show, createResource, createSignal } from "solid-js";

import { ConfigOption, DetectedAgent, Settings, api, localActor, setLocalName } from "../api";
import { agentPrefs, applyTheme, optionOf, withAgentPrefs } from "../settings";
import Modal from "./Modal";

/** Liste déroulante d'une option de session (modèle, effort). `null` : la
 * valeur par défaut de l'agent. */
export function OptionSelect(props: {
  option: ConfigOption | undefined;
  value: string | null;
  label: string;
  onChange: (v: string | null) => void;
}) {
  return (
    <Show when={props.option} fallback={<span class="muted small">—</span>}>
      {(o) => (
        <select
          aria-label={props.label}
          value={props.value ?? ""}
          onChange={(e) => props.onChange(e.currentTarget.value || null)}
        >
          <option value="">Par défaut ({o().values.find((v) => v.value === o().currentValue)?.name ?? o().currentValue})</option>
          <For each={o().values}>{(v) => <option value={v.value}>{v.name}</option>}</For>
        </select>
      )}
    </Show>
  );
}

/** Réglages de l'application : général, agents utilisés, modèles et effort. */
export default function SettingsDialog(props: { onClose: () => void }) {
  const [settings, { mutate }] = createResource(api.settings);
  const [discovery, { refetch }] = createResource(api.agents);
  const [me, setMe] = createSignal(localActor().name);
  const [saving, setSaving] = createSignal(false);

  const save = async (next: Settings) => {
    mutate(next);
    applyTheme(next.theme);
    setSaving(true);
    try {
      await api.saveSettings(next);
      await refetch();
    } finally {
      setSaving(false);
    }
  };

  const row = (s: Settings, a: DetectedAgent) => {
    const prefs = agentPrefs(s, a.id);
    return (
      <tr classList={{ disabled: !prefs.enabled }}>
        <td>
          <input
            type="checkbox"
            aria-label={`Utiliser ${a.name}`}
            checked={prefs.enabled}
            onChange={(e) => save(withAgentPrefs(s, a.id, { enabled: e.currentTarget.checked }))}
          />
        </td>
        <td>
          <span class="agent-name">{a.name}</span>
          <div class="muted small">{a.version ?? a.vendor}</div>
        </td>
        <td>
          <span class={`chip ${a.status.state}`} title={a.status.state === "failed" ? a.status.message : ""}>
            {{ detected: prefs.enabled ? "Détecté" : "Désactivé", connecting: "Connexion…", ready: "Connecté", failed: "Injoignable" }[a.status.state]}
          </span>
        </td>
        <td>
          <OptionSelect
            label={`Modèle de ${a.name}`}
            option={optionOf(a, "model")}
            value={prefs.model}
            onChange={(model) => save(withAgentPrefs(s, a.id, { model }))}
          />
        </td>
        <td>
          <OptionSelect
            label={`Effort de ${a.name}`}
            option={optionOf(a, "thought_level")}
            value={prefs.effort}
            onChange={(effort) => save(withAgentPrefs(s, a.id, { effort }))}
          />
        </td>
        <td>
          <input
            type="radio"
            name="default-agent"
            aria-label={`${a.name} par défaut`}
            disabled={!prefs.enabled}
            checked={s.defaultAgent === a.id}
            onChange={() => save({ ...s, defaultAgent: a.id })}
          />
        </td>
      </tr>
    );
  };

  return (
    <Modal title="Réglages" onClose={props.onClose} wide>
      <Show when={settings()} fallback={<p class="muted">Chargement…</p>}>
        {(s) => (
          <div class="settings">
            <section>
              <h3>Général</h3>
              <label class="field">
                Ton nom
                <input
                  value={me()}
                  onChange={(e) => {
                    setLocalName(e.currentTarget.value);
                    setMe(localActor().name);
                  }}
                />
              </label>
              <label class="field">
                Thème
                <select value={s().theme} onChange={(e) => save({ ...s(), theme: e.currentTarget.value as Settings["theme"] })}>
                  <option value="system">Comme le système</option>
                  <option value="light">Clair</option>
                  <option value="dark">Sombre</option>
                </select>
              </label>
              <label class="field">
                Les agents écrivent
                <select
                  value={s().writeMode}
                  onChange={(e) => save({ ...s(), writeMode: e.currentTarget.value as Settings["writeMode"] })}
                >
                  <option value="direct">Directement (annulable)</option>
                  <option value="suggestion">En suggestion à accepter</option>
                </select>
              </label>
            </section>

            <section>
              <h3>
                Agents
                <button
                  class="link small"
                  disabled={discovery()?.scanning}
                  onClick={async () => {
                    await api.scanAgents();
                    await refetch();
                  }}
                >
                  {discovery()?.scanning ? "Détection en cours…" : "Relancer la détection"}
                </button>
              </h3>
              <p class="muted small">
                Coche les agents à utiliser. Les modèles et niveaux d'effort sont ceux que chaque agent
                propose, y compris les modèles locaux qu'il sait joindre.
              </p>
              <table class="agents-table">
                <thead>
                  <tr>
                    <th>Actif</th>
                    <th>Agent</th>
                    <th>État</th>
                    <th>Modèle</th>
                    <th>Effort</th>
                    <th>Par défaut</th>
                  </tr>
                </thead>
                <tbody>
                  <For
                    each={discovery()?.agents ?? []}
                    fallback={
                      <tr>
                        <td colSpan={6} class="muted small">
                          Aucun agent trouvé sur ce PC.
                        </td>
                      </tr>
                    }
                  >
                    {(a) => row(s(), a)}
                  </For>
                </tbody>
              </table>
            </section>

            <Show when={(discovery()?.localServers.length ?? 0) > 0}>
              <section>
                <h3>Modèles locaux détectés</h3>
                <p class="muted small">Ils s'utilisent à travers un agent qui sait les joindre (opencode, Qwen Code, pi…).</p>
                <ul class="plain">
                  <For each={discovery()!.localServers}>
                    {(l) => (
                      <li>
                        <span class="agent-name">{l.name}</span>{" "}
                        <span class="muted small">
                          {l.baseUrl} · {l.models.join(", ") || "aucun modèle chargé"}
                        </span>
                      </li>
                    )}
                  </For>
                </ul>
              </section>
            </Show>
            <p class="muted small">{saving() ? "Enregistrement…" : "Enregistré automatiquement."}</p>
          </div>
        )}
      </Show>
    </Modal>
  );
}
