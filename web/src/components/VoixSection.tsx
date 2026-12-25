import { For, Show, createResource, createSignal } from "solid-js";

import { Settings, VoiceBusy, VoiceEngine, VoiceSensitivity, api } from "../api";
import { condenseurs, mots, phrases } from "../conversation";
import { errorText } from "../dossiers";
import { LANGUES, MOTEURS_VOIX, PENDANT_LE_TRAVAIL, SENSIBILITES, afficher } from "../heritage";
import { applyProgress, toolHint } from "../voix";
import { AIDE_RACCOURCI, Choix, Nombre, Raccourci } from "./Champs";
import Ligne, { Groupe } from "./Ligne";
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
    const st = etat();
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
  // Lire une ressource en échec relance son erreur.
  const etat = () => (status.error ? undefined : status());
  const serveurs = () => (decouverte.error ? [] : (decouverte()?.localServers ?? []));
  const transcription = () => (etat()?.models ?? []).filter((m) => m.usage === "transcription");

  return (
    <section class="voix">
      <Groupe titre="Dictée">
        <Ligne nom="Transcription">
          {(l) => (
            <Choix
              {...l}
              label="Voix : transcription"
              valeur={s().voiceEngine}
              options={MOTEURS_VOIX}
              onChange={(v) => props.save({ ...s(), voiceEngine: v as VoiceEngine })}
            />
          )}
        </Ligne>
        <Ligne nom="Modèle">
          {(l) => (
            <Choix
              {...l}
              label="Voix : modèle"
              valeur={s().voiceModel}
              options={[
                { valeur: "auto", libelle: afficher("voiceModel", "auto") },
                ...transcription().map((m) => ({ valeur: m.id, libelle: m.name })),
              ]}
              onChange={(voiceModel) => props.save({ ...s(), voiceModel })}
            />
          )}
        </Ligne>
        <Ligne nom="Langue">
          {(l) => (
            <Choix
              {...l}
              label="Voix : langue"
              valeur={s().voiceLanguage}
              options={LANGUES}
              onChange={(voiceLanguage) => props.save({ ...s(), voiceLanguage })}
            />
          )}
        </Ligne>
        <Ligne nom="Envoyer le texte dicté sans attendre">
          {(l) => (
            <input
              {...l}
              type="checkbox"
              aria-label="Voix : envoi automatique"
              checked={s().voiceAutoSend}
              onChange={(e) => props.save({ ...s(), voiceAutoSend: e.currentTarget.checked })}
            />
          )}
        </Ligne>
        <Ligne nom="Maintenir pour parler" aide={AIDE_RACCOURCI}>
          {(l) => (
            <Raccourci
              {...l}
              label="Touche pour parler"
              valeur={s().voiceShortcut}
              onChange={(voiceShortcut) => props.save({ ...s(), voiceShortcut })}
            />
          )}
        </Ligne>
      </Groupe>

      <Groupe titre="Conversation continue">
        <Ligne nom="Silence qui finit une demande (ms)">
          {(l) => (
            <Nombre
              {...l}
              label="Conversation : silence"
              min={300}
              max={10_000}
              pas={100}
              valeur={s().voicePause}
              onChange={(voicePause) => props.save({ ...s(), voicePause })}
            />
          )}
        </Ligne>
        <Ligne nom="Délai pour annuler l'envoi (ms)">
          {(l) => (
            <Nombre
              {...l}
              label="Conversation : délai"
              min={0}
              max={10_000}
              pas={100}
              valeur={s().voiceDelay}
              onChange={(voiceDelay) => props.save({ ...s(), voiceDelay })}
            />
          )}
        </Ligne>
        <Ligne nom="Condenseur" aide="Un modèle local retire les hésitations avant l'envoi.">
          {(l) => (
            <Choix
              {...l}
              label="Conversation : condenseur"
              valeur={s().voiceCondenser}
              options={[
                { valeur: "", libelle: afficher("voiceCondenser", "") },
                ...condenseurs(serveurs(), s().voiceCondenser),
              ]}
              onChange={(voiceCondenser) => props.save({ ...s(), voiceCondenser })}
            />
          )}
        </Ligne>
        <Ligne nom="Pendant qu'un agent travaille">
          {(l) => (
            <Choix
              {...l}
              label="Conversation : pendant le travail"
              valeur={s().voiceBusy}
              options={PENDANT_LE_TRAVAIL}
              onChange={(v) => props.save({ ...s(), voiceBusy: v as VoiceBusy })}
            />
          )}
        </Ligne>
        <Ligne nom="Sensibilité du micro">
          {(l) => (
            <Choix
              {...l}
              label="Conversation : sensibilité"
              valeur={s().voiceSensitivity}
              options={SENSIBILITES}
              onChange={(v) => props.save({ ...s(), voiceSensitivity: v as VoiceSensitivity })}
            />
          )}
        </Ligne>
      </Groupe>

      <Groupe titre="Phrases qui commandent" aide="Séparées par des virgules.">
        <For each={COMMANDES}>
          {(c) => (
            <Ligne nom={c.libelle}>
              {(l) => (
                <input
                  {...l}
                  value={phrases(s().voiceWords[c.cle])}
                  onChange={(e) => props.save({ ...s(), voiceWords: { ...s().voiceWords, [c.cle]: mots(e.currentTarget.value) } })}
                />
              )}
            </Ligne>
          )}
        </For>
      </Groupe>

      <Groupe nu titre="Modèles de transcription">
        <Show when={erreur() ?? (status.error && errorText(status.error))}>
          <p class="error small" role="alert">
            {erreur() ?? errorText(status.error)}
          </p>
        </Show>
        <Modeles
          models={etat()?.models ?? []}
          onInstall={(id) => agir(() => api.installModel(id))}
          onRemove={(id) => agir(() => api.removeModel(id))}
        />
        <Show when={etat()?.engines.length === 0}>
          <p class="liste-vide">Ce Binome est compilé sans moteur de transcription : seuls les outils du PC servent.</p>
        </Show>
        <div class="groupe-lignes">
          <Ligne nom="Dossier des modèles">
            {(l) => (
              <input
                {...l}
                class="mono"
                placeholder={etat()?.modelsDir ?? ""}
                value={s().modelsDir ?? ""}
                onChange={(e) => agir(() => props.save({ ...s(), modelsDir: e.currentTarget.value.trim() || null }))}
              />
            )}
          </Ligne>
        </div>
      </Groupe>

      <Groupe
        nu
        titre="Outils de dictée du PC"
        action={
          <button
            class="petit discret"
            disabled={scanning()}
            onClick={async () => {
              setScanning(true);
              await agir(() => api.scanVoix());
              setScanning(false);
            }}
          >
            {scanning() ? "Détection en cours…" : "Relancer la détection"}
          </button>
        }
      >
        <ul class="liste-reglages outils-voix">
          <For each={etat()?.tools ?? []} fallback={<li class="liste-vide">Aucun outil de dictée trouvé sur ce PC.</li>}>
            {(t) => (
              <li data-id={t.id}>
                <div class="element-texte">
                  <span class="element-nom">{t.name}</span>
                  <span class="ligne-aide">{toolHint(t)}</span>
                </div>
                <span class="chip" classList={{ ready: t.working, failed: !t.working }}>
                  {t.working ? "prêt" : t.service === "inactive" ? "service arrêté" : "injoignable"}
                </span>
              </li>
            )}
          </For>
        </ul>
      </Groupe>
    </section>
  );
}
