import { For, Show, createResource, createSignal } from "solid-js";

import { Settings, VoiceBusy, VoiceEngine, VoiceSensitivity, api } from "../api";
import { condenseurs, mots, phrases } from "../conversation";
import { errorText } from "../dossiers";
import { LANGUES, MOTEURS_VOIX, PENDANT_LE_TRAVAIL, SENSIBILITES, afficher } from "../heritage";
import { parseShortcut, shortcutFromEvent } from "../securite";
import { applyProgress, toolHint } from "../voix";
import Modeles, { suivreProgression } from "./Modeles";

const COMMANDES = [
  { cle: "stop", libelle: "Dire pour arrêter les agents" },
  { cle: "wait", libelle: "Dire pour garder la demande ouverte" },
  { cle: "cancel", libelle: "Dire pour oublier la demande" },
] as const;

/** Rubrique « Voix » des réglages de l'application : qui transcrit, quel
 * modèle, quelle langue, l'envoi automatique, la touche « maintenir pour
 * parler », le dossier des modèles, les modèles et les outils du PC (voir
 * docs/voix.md). */
export default function VoixSection(props: { settings: Settings; save: (s: Settings) => Promise<void> }) {
  const [status, { mutate, refetch }] = createResource(() => api.voix());
  const [decouverte] = createResource(api.harnesses);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [scanning, setScanning] = createSignal(false);
  const s = () => props.settings;

  suivreProgression((p) => {
    const st = status();
    if (!st) return;
    mutate({ ...st, models: applyProgress(st.models, p) });
    // Un modèle prêt (ou effacé) change ce qui est utilisable.
    if (p.state !== "downloading") refetch();
  });

  const agir = async (f: () => Promise<unknown>) => {
    setErreur(null);
    try {
      await f();
    } catch (e) {
      setErreur(errorText(e));
    }
    await refetch();
  };
  const transcription = () => (status()?.models ?? []).filter((m) => m.usage === "transcription");

  return (
    <section class="voix">
      <h3>Voix</h3>
      <p class="muted small">
        Le bouton « Dicter » du champ de la conversation, et la touche maintenue, écrivent ce que tu dis. Par
        défaut Binome transcrit sur ce PC avec un modèle local : rien ne part sur Internet, sauf le
        téléchargement d'un modèle que tu demandes.
      </p>
      <label class="field">
        Transcription
        <select
          aria-label="Voix : transcription"
          value={s().voiceEngine}
          onChange={(e) => props.save({ ...s(), voiceEngine: e.currentTarget.value as VoiceEngine })}
        >
          <For each={MOTEURS_VOIX}>{(c) => <option value={c.valeur}>{c.libelle}</option>}</For>
        </select>
      </label>
      <label class="field">
        Modèle
        <select aria-label="Voix : modèle" value={s().voiceModel} onChange={(e) => props.save({ ...s(), voiceModel: e.currentTarget.value })}>
          <option value="auto">automatique (le premier installé)</option>
          <For each={transcription()}>{(m) => <option value={m.id}>{m.name}</option>}</For>
        </select>
      </label>
      <label class="field">
        Langue
        <select
          aria-label="Voix : langue"
          value={s().voiceLanguage}
          onChange={(e) => props.save({ ...s(), voiceLanguage: e.currentTarget.value })}
        >
          <For each={LANGUES}>{(c) => <option value={c.valeur}>{c.libelle}</option>}</For>
        </select>
      </label>
      <label class="field">
        Envoyer le texte dicté sans attendre
        <input
          type="checkbox"
          aria-label="Voix : envoi automatique"
          checked={s().voiceAutoSend}
          onChange={(e) => props.save({ ...s(), voiceAutoSend: e.currentTarget.checked })}
        />
      </label>
      <label class="field">
        Maintenir pour parler
        <input
          class="mono"
          aria-label="Touche pour parler"
          readOnly
          value={s().voiceShortcut}
          onKeyDown={(e) => {
            if (e.key === "Tab") return;
            e.preventDefault();
            const combo = shortcutFromEvent(e);
            if (combo && parseShortcut(combo)) props.save({ ...s(), voiceShortcut: combo });
          }}
        />
      </label>

      <h4>Conversation continue</h4>
      <p class="muted small">
        Le bouton « Converser » garde le micro ouvert : chaque demande part quand tu te tais. Un petit modèle
        local peut retirer les hésitations avant l'envoi ; ton texte exact reste sous le message. Une demande
        dite n'approuve jamais une action sensible.
      </p>
      <label class="field">
        Silence qui finit une demande (ms)
        <input
          type="number"
          min="300"
          max="10000"
          step="100"
          aria-label="Conversation : silence"
          value={s().voicePause}
          onChange={(e) => agir(() => props.save({ ...s(), voicePause: e.currentTarget.valueAsNumber }))}
        />
      </label>
      <label class="field">
        Délai pour annuler l'envoi (ms)
        <input
          type="number"
          min="0"
          max="10000"
          step="100"
          aria-label="Conversation : délai"
          value={s().voiceDelay}
          onChange={(e) => agir(() => props.save({ ...s(), voiceDelay: e.currentTarget.valueAsNumber }))}
        />
      </label>
      <label class="field">
        Condenseur
        <select
          aria-label="Conversation : condenseur"
          value={s().voiceCondenser}
          onChange={(e) => props.save({ ...s(), voiceCondenser: e.currentTarget.value })}
        >
          <option value="">{afficher("voiceCondenser", "")}</option>
          <For each={condenseurs(decouverte()?.localServers ?? [], s().voiceCondenser)}>
            {(c) => <option value={c.valeur}>{c.libelle}</option>}
          </For>
        </select>
      </label>
      <label class="field">
        Pendant qu'un agent travaille
        <select
          aria-label="Conversation : pendant le travail"
          value={s().voiceBusy}
          onChange={(e) => props.save({ ...s(), voiceBusy: e.currentTarget.value as VoiceBusy })}
        >
          <For each={PENDANT_LE_TRAVAIL}>{(c) => <option value={c.valeur}>{c.libelle}</option>}</For>
        </select>
      </label>
      <label class="field">
        Sensibilité du micro
        <select
          aria-label="Conversation : sensibilité"
          value={s().voiceSensitivity}
          onChange={(e) => props.save({ ...s(), voiceSensitivity: e.currentTarget.value as VoiceSensitivity })}
        >
          <For each={SENSIBILITES}>{(c) => <option value={c.valeur}>{c.libelle}</option>}</For>
        </select>
      </label>
      <For each={COMMANDES}>
        {(c) => (
          <label class="field">
            {c.libelle}
            <input
              aria-label={c.libelle}
              value={phrases(s().voiceWords[c.cle])}
              onChange={(e) =>
                agir(() => props.save({ ...s(), voiceWords: { ...s().voiceWords, [c.cle]: mots(e.currentTarget.value) } }))
              }
            />
          </label>
        )}
      </For>

      <h4>Où sont les modèles</h4>
      <label class="field">
        Dossier des modèles
        <input
          class="mono"
          aria-label="Dossier des modèles"
          placeholder={status()?.modelsDir ?? ""}
          value={s().modelsDir ?? ""}
          onChange={(e) =>
            agir(() => props.save({ ...s(), modelsDir: e.currentTarget.value.trim() === "" ? null : e.currentTarget.value.trim() }))
          }
        />
      </label>
      <Show when={erreur()}>
        <p class="error small" role="alert">
          {erreur()}
        </p>
      </Show>

      <h4>Modèles</h4>
      <Modeles
        models={status()?.models ?? []}
        onInstall={(id) => agir(() => api.installModel(id))}
        onRemove={(id) => agir(() => api.removeModel(id))}
      />
      <Show when={status() && status()!.engines.length === 0}>
        <p class="muted small">Ce Binome est compilé sans moteur de transcription : seuls les outils du PC servent.</p>
      </Show>

      <h4>
        Outils de dictée du PC
        <button
          class="link small"
          disabled={scanning()}
          onClick={async () => {
            setScanning(true);
            await agir(() => api.scanVoix());
            setScanning(false);
          }}
        >
          {scanning() ? "Détection en cours…" : "Relancer la détection"}
        </button>
      </h4>
      <ul class="outils-voix">
        <For each={status()?.tools ?? []} fallback={<li class="muted small">Aucun outil de dictée trouvé sur ce PC.</li>}>
          {(t) => (
            <li data-id={t.id}>
              <span class="agent-name">{t.name}</span>{" "}
              <span class="chip" classList={{ ready: t.working, failed: !t.working }}>
                {t.working ? "prêt" : t.service === "inactive" ? "service arrêté" : "injoignable"}
              </span>
              <div class="muted small">{toolHint(t)}</div>
            </li>
          )}
        </For>
      </ul>
    </section>
  );
}
