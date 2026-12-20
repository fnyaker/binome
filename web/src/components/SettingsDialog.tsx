import { For, Show, createResource, createSignal } from "solid-js";

import { ConfigOption, ExtraFolder, Harness, Settings, api, localActor, setLocalName } from "../api";
import { errorText } from "../dossiers";
import {
  CONTAINER_CHOICES,
  THEME_CHOICES,
  applyTheme,
  containerStatus,
  enSerie,
  harnessPrefs,
  optionOf,
  withContainers,
  withHarnessPrefs,
  withRelayLimit,
  withSubagentLimit,
} from "../settings";
import { definirAccents } from "../theme/accent";
import AccentField from "./AccentField";
import FoldersSection from "./FoldersSection";
import Modal from "./Modal";

/** Liste déroulante d'une option de session (modèle, effort). `null` : la
 * valeur par défaut du harness. */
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

/** Réglages de l'application : général, harness utilisés, modèles et effort par défaut. */
export default function SettingsDialog(props: { onClose: () => void }) {
  const [settings, { mutate, refetch: reload }] = createResource(api.settings);
  const [discovery, { refetch }] = createResource(api.harnesses);
  const [me, setMe] = createSignal(localActor().name);
  const [saving, setSaving] = createSignal(false);

  // Un enregistrement à la fois : le moteur reçoit les changements dans l'ordre.
  const enregistrer = enSerie(api.saveSettings);
  const save = async (next: Settings) => {
    mutate(next);
    applyTheme(next.theme);
    definirAccents({ app: next.accent });
    setSaving(true);
    try {
      await enregistrer(next);
      await refetch();
    } finally {
      setSaving(false);
    }
  };

  // Les dossiers sont vérifiés par le moteur : un refus remet la liste
  // enregistrée et rend le message ; une réussite reprend les chemins normalisés.
  const saveFolders = async (s: Settings, extraFolders: ExtraFolder[]): Promise<string | null> => {
    try {
      await save({ ...s, extraFolders });
      await reload();
      return null;
    } catch (e) {
      await reload();
      return errorText(e);
    }
  };

  const row = (s: Settings, a: Harness) => {
    const prefs = harnessPrefs(s, a.id);
    return (
      <tr classList={{ disabled: !prefs.enabled }}>
        <td>
          <input
            type="checkbox"
            aria-label={`Utiliser ${a.name}`}
            checked={prefs.enabled}
            onChange={(e) => save(withHarnessPrefs(s, a.id, { enabled: e.currentTarget.checked }))}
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
            onChange={(model) => save(withHarnessPrefs(s, a.id, { model }))}
          />
        </td>
        <td>
          <OptionSelect
            label={`Effort de ${a.name}`}
            option={optionOf(a, "thought_level")}
            value={prefs.effort}
            onChange={(effort) => save(withHarnessPrefs(s, a.id, { effort }))}
          />
        </td>
        <td>
          <input
            type="radio"
            name="default-harness"
            aria-label={`${a.name} par défaut`}
            disabled={!prefs.enabled}
            checked={s.defaultHarness === a.id}
            onChange={() => save({ ...s, defaultHarness: a.id })}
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
                  <For each={THEME_CHOICES}>{(c) => <option value={c.value}>{c.label}</option>}</For>
                </select>
              </label>
              <AccentField
                label="Accent"
                inherit="Citron vert"
                value={s().accent}
                onChange={(accent) => save({ ...s(), accent })}
              />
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
              <label class="field">
                Échanges entre agents avant pause
                <input
                  type="number"
                  min="1"
                  step="1"
                  value={s().relayLimit}
                  onChange={(e) => save(withRelayLimit(s(), e.currentTarget.valueAsNumber))}
                />
              </label>
              <label class="field">
                Sous-agents par agent
                <input
                  type="number"
                  min="0"
                  step="1"
                  aria-label="Sous-agents par agent"
                  value={s().subagentLimit}
                  onChange={(e) => save(withSubagentLimit(s(), e.currentTarget.valueAsNumber))}
                />
              </label>
              <label class="field">
                Conteneurs
                <select
                  value={s().containers}
                  onChange={(e) => save(withContainers(s(), e.currentTarget.value as Settings["containers"]))}
                >
                  <For each={CONTAINER_CHOICES}>{(c) => <option value={c.value}>{c.label}</option>}</For>
                </select>
              </label>
              <p class="muted small">
                Chaque agent travaille dans un conteneur où il est root ; seuls le dossier de travail du projet
                et les dossiers ci-dessous sont partagés avec ce PC.{" "}
                <Show when={discovery()}>{(d) => <span class="container-status">{containerStatus(d().containerRuntimes)}.</span>}</Show>
              </p>
            </section>

            <FoldersSection
              folders={s().extraFolders ?? []}
              onPc={s().containers === "off"}
              onChange={(list) => saveFolders(s(), list)}
            />

            <section>
              <h3>
                Harness
                <button
                  class="link small"
                  disabled={discovery()?.scanning}
                  onClick={async () => {
                    await api.scanHarnesses();
                    await refetch();
                  }}
                >
                  {discovery()?.scanning ? "Détection en cours…" : "Relancer la détection"}
                </button>
              </h3>
              <p class="muted small">
                Un harness est un programme installé sur ce PC qui fait tourner une IA ; il peut fournir
                plusieurs agents à un projet. Le harness par défaut fournit l'agent « Assistant » des
                nouveaux projets. Les modèles et niveaux d'effort sont ceux que chaque harness propose.
              </p>
              <table class="agents-table">
                <thead>
                  <tr>
                    <th>Actif</th>
                    <th>Harness</th>
                    <th>État</th>
                    <th>Modèle par défaut</th>
                    <th>Effort par défaut</th>
                    <th>Par défaut</th>
                  </tr>
                </thead>
                <tbody>
                  <For
                    each={discovery()?.harnesses ?? []}
                    fallback={
                      <tr>
                        <td colSpan={6} class="muted small">
                          Aucun harness trouvé sur ce PC.
                        </td>
                      </tr>
                    }
                  >
                    {(a) => row(s(), a)}
                  </For>
                </tbody>
              </table>
            </section>

            <p class="muted small">{saving() ? "Enregistrement…" : "Enregistré automatiquement."}</p>
          </div>
        )}
      </Show>
    </Modal>
  );
}
