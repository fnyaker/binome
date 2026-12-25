import { For, Show, createResource, createSignal } from "solid-js";

import { Settings, VoiceBusy, VoiceEngine, VoiceSensitivity, api } from "../api";
import { condenseurs, mots, phrases } from "../conversation";
import { errorText } from "../dossiers";
import { LANGUES, MOTEURS_VOIX, PENDANT_LE_TRAVAIL, SENSIBILITES, afficher } from "../heritage";
import { parseShortcut, shortcutFromEvent } from "../securite";
import { applyProgress, toolHint } from "../voix";
import ChampNombre from "./ChampNombre";
import Modeles, { suivreProgression } from "./Modeles";

const COMMANDES = [
  { cle: "stop", libelle: "Pour arrêter les agents" },
  { cle: "wait", libelle: "Pour garder la demande ouverte" },
  { cle: "cancel", libelle: "Pour oublier la demande" },
] as const;

/** Rubrique « Voix » des réglages de l'application : qui transcrit, quel
 * modèle, quelle langue, l'envoi automatique, la touche « maintenir pour
 * parler », le dossier des modèles, les modèles et les outils du PC (voir
 * docs/voix.md). */
export default function VoixSection(props: { settings: Settings; save: (s: Settings) => Promise<string | null> }) {
  const [status, { mutate, refetch }] = createResource(() => api.voix().catch(() => undefined));
  const [decouverte] = createResource(() => api.harnesses().catch(() => undefined));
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
  const regler = async (change: Partial<Settings>) => {
    setErreur(await props.save({ ...s(), ...change }));
    await refetch();
  };
  const transcription = () => (status()?.models ?? []).filter((m) => m.usage === "transcription");
  const pret = () => {
    const a = status()?.action;
    return a?.kind === "record" ? status()!.models.find((m) => m.id === a.model)?.name : undefined;
  };
  const parBinome = () => s().voiceEngine === "binome";

  return (
    <section class="voix">
      <h3>Voix</h3>
      <p class="muted small">
        Sous la conversation : « Dicter » écrit ce que tu dis dans le champ ; « Converser » garde le micro ouvert et
        envoie chaque demande quand tu te tais. Ta voix reste sur ce PC.
      </p>
      <label class="field">
        Transcription
        <select
          aria-label="Voix : transcription"
          value={s().voiceEngine}
          onChange={(e) => void regler({ voiceEngine: e.currentTarget.value as VoiceEngine })}
        >
          <For each={MOTEURS_VOIX}>{(c) => <option value={c.valeur}>{c.libelle}</option>}</For>
        </select>
      </label>
      <Show when={erreur()}>
        <p class="error small" role="alert">
          {erreur()}
        </p>
      </Show>

      <Show when={parBinome()}>
        <h4>Modèles</h4>
        <Show when={status()}>
          <p class="small" role="status">
            <Show
              when={status()!.engines.length > 0}
              fallback="Ce Binome ne sait pas transcrire lui-même : choisis l'outil de dictée du PC."
            >
              {pret() ? `Prêt, avec ${pret()}.` : "Pas encore prêt : installe un modèle ci-dessous."}
            </Show>
          </p>
        </Show>
        <Modeles
          models={status()?.models ?? []}
          onInstall={(id) => agir(() => api.installModel(id))}
          onRemove={(id) => agir(() => api.removeModel(id))}
        />
        <label class="field">
          Modèle utilisé
          <select aria-label="Voix : modèle" value={s().voiceModel} onChange={(e) => void regler({ voiceModel: e.currentTarget.value })}>
            <option value="auto">automatique (le premier installé)</option>
            <For each={transcription()}>
              {(m) => (
                <option value={m.id} selected={m.id === s().voiceModel}>
                  {m.name}
                  {m.state === "installed" ? "" : " (à installer)"}
                </option>
              )}
            </For>
          </select>
        </label>
        <label class="field">
          Dossier des modèles
          <input
            class="mono"
            aria-label="Dossier des modèles"
            placeholder={status()?.modelsDir ?? ""}
            value={s().modelsDir ?? ""}
            onChange={(e) => void regler({ modelsDir: e.currentTarget.value.trim() || null })}
          />
        </label>
      </Show>

      <Show when={s().voiceEngine !== "off"}>
        <h4>Dicter</h4>
        <Show when={parBinome()}>
          <label class="field">
            Langue
            <select aria-label="Voix : langue" value={s().voiceLanguage} onChange={(e) => void regler({ voiceLanguage: e.currentTarget.value })}>
              <For each={LANGUES}>{(c) => <option value={c.valeur}>{c.libelle}</option>}</For>
            </select>
          </label>
          <label class="field">
            Envoyer le message aussitôt dicté
            <input
              type="checkbox"
              aria-label="Voix : envoi automatique"
              checked={s().voiceAutoSend}
              onChange={(e) => void regler({ voiceAutoSend: e.currentTarget.checked })}
            />
          </label>
        </Show>
        <label class="field">
          Touches à maintenir pour parler
          <input
            class="mono"
            aria-label="Touche pour parler"
            title="Clique ici, puis presse le raccourci voulu, avec Ctrl, Alt ou Meta"
            readOnly
            value={s().voiceShortcut}
            onKeyDown={(e) => {
              if (e.key === "Tab" || e.key === "Escape") return;
              e.preventDefault();
              const combo = shortcutFromEvent(e);
              if (combo && parseShortcut(combo)) void regler({ voiceShortcut: combo });
            }}
          />
        </label>
      </Show>

      <Show when={parBinome()}>
        <h4>Converser</h4>
        <label class="field">
          Silence qui finit une demande (secondes)
          <ChampNombre
            label="Conversation : silence"
            min={0.3}
            max={10}
            pas={0.1}
            value={s().voicePause / 1000}
            onChange={(n) => void regler({ voicePause: Math.round(n * 1000) })}
          />
        </label>
        <label class="field">
          Temps pour annuler l'envoi (secondes)
          <ChampNombre
            label="Conversation : délai"
            min={0}
            max={10}
            pas={0.1}
            value={s().voiceDelay / 1000}
            onChange={(n) => void regler({ voiceDelay: Math.round(n * 1000) })}
          />
        </label>
        <label class="field">
          Sensibilité du micro
          <select
            aria-label="Conversation : sensibilité"
            value={s().voiceSensitivity}
            onChange={(e) => void regler({ voiceSensitivity: e.currentTarget.value as VoiceSensitivity })}
          >
            <For each={SENSIBILITES}>{(c) => <option value={c.valeur}>{c.libelle}</option>}</For>
          </select>
        </label>
        <label class="field">
          Si l'agent travaille quand tu parles
          <select
            aria-label="Conversation : pendant le travail"
            value={s().voiceBusy}
            onChange={(e) => void regler({ voiceBusy: e.currentTarget.value as VoiceBusy })}
          >
            <For each={PENDANT_LE_TRAVAIL}>{(c) => <option value={c.valeur}>{c.libelle}</option>}</For>
          </select>
        </label>
        <label class="field">
          Retirer les hésitations avec
          <select
            aria-label="Conversation : condenseur"
            value={s().voiceCondenser}
            onChange={(e) => void regler({ voiceCondenser: e.currentTarget.value })}
          >
            <option value="">{afficher("voiceCondenser", "")}</option>
            <For each={condenseurs(decouverte()?.localServers ?? [], s().voiceCondenser)}>
              {(c) => (
                <option value={c.valeur} selected={c.valeur === s().voiceCondenser}>
                  {c.libelle}
                </option>
              )}
            </For>
          </select>
        </label>
        <p class="muted small">
          Un petit modèle local (Ollama, LM Studio…) ; ton texte exact reste sous le message. Une demande dite n'approuve
          jamais une action sensible.
        </p>
        <details>
          <summary>Mots qui commandent</summary>
          <For each={COMMANDES}>
            {(c) => (
              <label class="field">
                {c.libelle}
                <input
                  aria-label={c.libelle}
                  title="Séparés par des virgules"
                  value={phrases(s().voiceWords[c.cle])}
                  onChange={(e) => void regler({ voiceWords: { ...s().voiceWords, [c.cle]: mots(e.currentTarget.value) } })}
                />
              </label>
            )}
          </For>
        </details>
      </Show>

      <Show when={s().voiceEngine === "tool"}>
        <h4>Outils de dictée du PC</h4>
        <ul class="outils-voix">
          <For
            each={status()?.tools ?? []}
            fallback={
              <li class="muted small">Aucun trouvé (VoxType, hyprwhspr, Superwhisper, Hex). Installe-en un, ou choisis « par Binome ».</li>
            }
          >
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
        <button
          class="link small"
          disabled={scanning()}
          onClick={async () => {
            setScanning(true);
            await agir(() => api.scanVoix());
            setScanning(false);
          }}
        >
          {scanning() ? "Détection en cours…" : "Chercher de nouveau"}
        </button>
      </Show>
    </section>
  );
}
