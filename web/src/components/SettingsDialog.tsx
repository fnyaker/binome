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
  withObservationDelay,
  withBusRate,
  withDropFolder,
} from "../settings";
import { MODES_APPROBATION } from "../heritage";
import { activerNotifications, desactiverNotifications, notificationsActives, notificationsPossibles } from "../notifications";
import { MODES_NAVIGATEUR, MODES_RESEAU } from "../reseau";
import { APPROVAL_KINDS, REGLAGES_CHANGES, parseShortcut, shortcutFromEvent } from "../securite";
import { definirAccents } from "../theme/accent";
import { COMPACTER_A, avecContexteModele, contexteModele } from "../contexte";
import AccentField from "./AccentField";
import AccesSection from "./AccesSection";
import AppareilSection from "./AppareilSection";
import ChampContexte from "./ChampContexte";
import FoldersSection from "./FoldersSection";
import LimitField from "./LimitField";
import Modal from "./Modal";
import { DomainesField, ListesReseau } from "./Reseau";
import SauvegardesSection from "./SauvegardesSection";
import SecretsSection from "./SecretsSection";
import ServeursMcpSection from "./ServeursMcpSection";
import CapturesSection from "./CapturesSection";
import VoixSection from "./VoixSection";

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
  const [catalogue] = createResource(api.networkLists);
  const [notifs, setNotifs] = createSignal(notificationsActives());
  const [notifRefus, setNotifRefus] = createSignal(false);
  const [erreurReseau, setErreurReseau] = createSignal<string | null>(null);
  // Les domaines sont vérifiés par le moteur : un refus remet les réglages
  // enregistrés et rend le message.
  const saveReseau = async (next: Settings) => {
    try {
      await save(next);
      setErreurReseau(null);
    } catch (e) {
      await reload();
      setErreurReseau(errorText(e));
    }
  };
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
      // Le bouton d'arrêt d'urgence suit le raccourci choisi.
      window.dispatchEvent(new CustomEvent(REGLAGES_CHANGES, { detail: next }));
      await refetch();
    } finally {
      setSaving(false);
    }
  };

  // Les dossiers et les sauvegardes sont vérifiés par le moteur : un refus remet la liste
  // enregistrée et rend le message ; une réussite reprend les chemins normalisés.
  const saveFolders = (s: Settings, extraFolders: ExtraFolder[]) => saveVerifie({ ...s, extraFolders });
  const saveVerifie = async (next: Settings): Promise<string | null> => {
    try {
      await save(next);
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
                Délai des observations (ms)
                <input
                  type="number"
                  min="100"
                  max="3600000"
                  step="100"
                  aria-label="Délai des observations (ms)"
                  value={s().observationDelay}
                  onChange={(e) => save(withObservationDelay(s(), e.currentTarget.valueAsNumber))}
                />
              </label>
              <label class="field">
                Bus des cartes : événements par seconde et par carte
                <input
                  type="number"
                  min="1"
                  max="1000"
                  step="1"
                  aria-label="Bus des cartes : événements par seconde et par carte"
                  value={s().busRate}
                  onChange={(e) => save(withBusRate(s(), e.currentTarget.valueAsNumber))}
                />
              </label>
              <label class="field">
                Dossier des fichiers déposés
                <input
                  type="text"
                  aria-label="Dossier des fichiers déposés"
                  value={s().dropFolder}
                  onChange={(e) => save(withDropFolder(s(), e.currentTarget.value))}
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

            <AppareilSection />

            <Show when={location.protocol !== "https:"}>
              <AccesSection />
            </Show>

            <section class="securite">
              <h3>Sécurité</h3>
              <p class="muted small">
                Ce que les agents peuvent faire sans toi. Chaque projet, et chaque agent, peut remplacer ces
                réglages dans les réglages du projet.
              </p>
              <For each={APPROVAL_KINDS}>
                {(k) => (
                  <label class="field">
                    Approbation : {k.label.toLowerCase()}
                    <select
                      aria-label={`Approbation : ${k.label}`}
                      value={s().approvals[k.kind] ?? "ask"}
                      onChange={(e) =>
                        save({ ...s(), approvals: { ...s().approvals, [k.kind]: e.currentTarget.value as "ask" } })
                      }
                    >
                      <For each={MODES_APPROBATION}>{(m) => <option value={m.valeur}>{m.libelle}</option>}</For>
                    </select>
                  </label>
                )}
              </For>
              <label class="field">
                Processeurs par conteneur
                <LimitField
                  label="Processeurs par conteneur"
                  value={s().cpus}
                  min={1}
                  auto="Automatique (moitié des cœurs)"
                  onChange={(cpus) => save({ ...s(), cpus })}
                />
              </label>
              <label class="field">
                Mémoire par conteneur (Mo)
                <LimitField
                  label="Mémoire par conteneur"
                  value={s().memory}
                  min={64}
                  auto="Automatique (4 Go)"
                  onChange={(memory) => save({ ...s(), memory })}
                />
              </label>
              <label class="field">
                Raccourci de l'arrêt d'urgence
                <input
                  class="mono"
                  aria-label="Raccourci de l'arrêt d'urgence"
                  readOnly
                  value={s().emergencyShortcut}
                  onKeyDown={(e) => {
                    if (e.key === "Tab") return;
                    e.preventDefault();
                    const combo = shortcutFromEvent(e);
                    if (combo && parseShortcut(combo)) save({ ...s(), emergencyShortcut: combo });
                  }}
                />
              </label>
              <label class="field">
                Notification quand une approbation attend
                <input
                  type="checkbox"
                  aria-label="Notification quand une approbation attend"
                  disabled={!notificationsPossibles()}
                  checked={notifs()}
                  onChange={async (e) => {
                    if (e.currentTarget.checked) setNotifRefus((await activerNotifications()) !== "granted");
                    else desactiverNotifications();
                    setNotifs(notificationsActives());
                  }}
                />
              </label>
              <Show when={notifRefus()}>
                <p class="error small" role="alert">
                  Le navigateur refuse les notifications : autorise-les pour cette page dans ses réglages.
                </p>
              </Show>
              <p class="muted small">
                Clique dans le champ et presse le raccourci voulu (avec Ctrl, Alt ou Meta). Il arrête tous les agents
                et les conteneurs du projet ouvert, ou de toute l'application depuis la liste des projets.
              </p>
            </section>

            <section class="reseau">
              <h3>Réseau des conteneurs</h3>
              <p class="muted small">
                En liste blanche, un agent ne joint que les domaines cochés ; en liste noire, tout sauf les domaines
                bloqués. Un domaine refusé se propose dans le fil, où tu peux l'autoriser. Le moteur, ses outils et
                les modèles locaux restent toujours joignables. Chaque projet et chaque agent peut remplacer ces
                réglages.
              </p>
              <label class="field">
                Réseau
                <select
                  aria-label="Réseau des conteneurs"
                  value={s().network}
                  onChange={(e) => saveReseau({ ...s(), network: e.currentTarget.value as Settings["network"] })}
                >
                  <For each={MODES_RESEAU}>{(m) => <option value={m.valeur}>{m.libelle}</option>}</For>
                </select>
              </label>
              <ListesReseau
                label="Listes cochées"
                catalogue={catalogue()}
                value={s().networkLists}
                onChange={(networkLists) => saveReseau({ ...s(), networkLists })}
              />
              <label class="field">
                Domaines autorisés
                <DomainesField
                  label="Domaines autorisés"
                  value={s().networkAllow}
                  onChange={(networkAllow) => saveReseau({ ...s(), networkAllow })}
                />
              </label>
              <label class="field">
                Domaines bloqués
                <DomainesField
                  label="Domaines bloqués"
                  value={s().networkBlock}
                  onChange={(networkBlock) => saveReseau({ ...s(), networkBlock })}
                />
              </label>
              <label class="field">
                Navigateur des agents
                <select
                  aria-label="Navigateur des agents"
                  value={s().browser}
                  onChange={(e) => saveReseau({ ...s(), browser: e.currentTarget.value as Settings["browser"] })}
                >
                  <For each={MODES_NAVIGATEUR}>{(m) => <option value={m.valeur}>{m.libelle}</option>}</For>
                </select>
              </label>
              <Show when={erreurReseau()}>
                <p class="error small" role="alert">
                  {erreurReseau()}
                </p>
              </Show>
            </section>

            <SecretsSection />

            <SauvegardesSection settings={s()} save={saveVerifie} />

            <VoixSection settings={s()} save={save} />

            <CapturesSection settings={s()} save={save} />

            <FoldersSection
              folders={s().extraFolders ?? []}
              onPc={s().containers === "off"}
              onChange={(list) => saveFolders(s(), list)}
            />

            <ServeursMcpSection
              serveurs={s().mcpServers ?? []}
              onChange={(mcpServers) => saveVerifie({ ...s(), mcpServers })}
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

            <section class="modeles">
              <h3>Modèles</h3>
              <p class="muted small">
                Le contexte de chaque modèle : la taille au-delà de laquelle Binome ne compte pas (vide : celle
                qu'annonce le harness), et le seuil où il compacte de lui-même, avec un résumé de passation (vide :
                {` ${COMPACTER_A} %`} ; 0 : jamais). Chaque projet et chaque agent peut les remplacer.
              </p>
              <table class="agents-table modeles-table">
                <thead>
                  <tr>
                    <th>Harness</th>
                    <th>Modèle</th>
                    <th>Contexte max</th>
                    <th>Compacter à</th>
                  </tr>
                </thead>
                <tbody>
                  <For
                    each={(discovery()?.harnesses ?? []).flatMap((a) =>
                      (optionOf(a, "model")?.values ?? []).map((v) => ({ a, v })),
                    )}
                    fallback={
                      <tr>
                        <td colSpan={4} class="muted small">
                          Aucun modèle annoncé par les harness de ce PC.
                        </td>
                      </tr>
                    }
                  >
                    {({ a, v }) => {
                      const m = () => contexteModele(s(), a.id, v.value);
                      return (
                        <tr data-modele={`${a.id}/${v.value}`}>
                          <td>{a.name}</td>
                          <td>{v.name}</td>
                          <td>
                            <ChampContexte
                              label={`Contexte max de ${a.name} ${v.name}`}
                              cle="contextMax"
                              value={m().contextMax}
                              placeholder="annoncé"
                              onChange={(contextMax) => save(avecContexteModele(s(), a.id, v.value, { contextMax }))}
                            />
                          </td>
                          <td>
                            <ChampContexte
                              label={`Compacter ${a.name} ${v.name} à`}
                              cle="compactAt"
                              value={m().compactAt}
                              placeholder={`${COMPACTER_A} %`}
                              onChange={(compactAt) => save(avecContexteModele(s(), a.id, v.value, { compactAt }))}
                            />
                          </td>
                        </tr>
                      );
                    }}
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
