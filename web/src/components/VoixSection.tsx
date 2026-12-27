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

/** Rubrique « Voix » des réglages de l'application : qui transcrit, puis les
 * modèles, la dictée et la conversation, ou les outils du PC ; ce qui ne sert
 * pas au choix du moment n'est pas montré (voir docs/voix.md). */
export default function VoixSection(props: { settings: Settings; save: (s: Settings) => Promise<string | null> }) {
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
  /** Le dernier réglage refusé, montré sur sa ligne. */
  const [refus, setRefus] = createSignal<{ nom: string; texte: string } | null>(null);
  const refusDe = (nom: string) => (refus()?.nom === nom ? refus()!.texte : null);
  const regler = async (nom: string, change: Partial<Settings>) => {
    const texte = await props.save({ ...s(), ...change });
    setRefus(texte === null ? null : { nom, texte });
    await refetch();
  };
  // Lire une ressource en échec relance son erreur ; relue, elle garde sa valeur.
  const etat = () => (status.error ? undefined : status.latest);
  const serveurs = () => (decouverte.error ? [] : (decouverte()?.localServers ?? []));
  const transcription = () => (etat()?.models ?? []).filter((m) => m.usage === "transcription");
  const pret = () => {
    const a = etat()?.action;
    return a?.kind === "record" ? etat()!.models.find((m) => m.id === a.model)?.name : undefined;
  };
  const parBinome = () => s().voiceEngine === "binome";
  const AIDES: Record<VoiceEngine, string> = {
    binome: "Ta voix reste sur ce PC.",
    tool: "Les modèles, la langue et la conversation continue de Binome ne servent pas.",
    off: "« Dicter » et « Converser » disparaissent de la conversation.",
  };
  const secondes = (cle: "voicePause" | "voiceDelay", nom: string, label: string, min: number) => (
    <Ligne nom={nom} refus={refusDe(cle)}>
      {(l) => (
        <Nombre
          {...l}
          label={label}
          min={min}
          max={10}
          pas={0.1}
          valeur={s()[cle] / 1000}
          onChange={(n) => regler(cle, { [cle]: Math.round(n * 1000) })}
        />
      )}
    </Ligne>
  );

  return (
    <section class="voix">
      <Groupe>
        <Ligne nom="Transcription" aide={AIDES[s().voiceEngine]} refus={refusDe("moteur")}>
          {(l) => (
            <Choix
              {...l}
              label="Voix : transcription"
              valeur={s().voiceEngine}
              options={MOTEURS_VOIX}
              onChange={(v) => regler("moteur", { voiceEngine: v as VoiceEngine })}
            />
          )}
        </Ligne>
      </Groupe>

      <Show when={parBinome()}>
        <Groupe
          nu
          titre="Modèles de transcription"
          aide={
            <Show when={etat()}>
              {(e) => (
                <span role="status">
                  <Show
                    when={e().engines.length > 0}
                    fallback="Ce Binome ne sait pas transcrire lui-même : choisis l'outil de dictée du PC."
                  >
                    {pret() ? `Prêt, avec ${pret()}.` : "Pas encore prêt : installe un modèle ci-dessous."}
                  </Show>
                </span>
              )}
            </Show>
          }
        >
          <Show when={erreur() ?? (status.error && errorText(status.error))}>
            <p class="error small" role="alert">
              {erreur() ?? errorText(status.error)}
            </p>
          </Show>
          <Modeles
            models={(etat()?.models ?? []).filter((m) => m.usage !== "sens")}
            onInstall={(id) => agir(() => api.installModel(id))}
            onRemove={(id) => agir(() => api.removeModel(id))}
          />
          <div class="groupe-lignes">
            <Ligne nom="Modèle utilisé" refus={refusDe("modèle")}>
              {(l) => (
                <Choix
                  {...l}
                  label="Voix : modèle"
                  valeur={s().voiceModel}
                  options={[
                    { valeur: "auto", libelle: afficher("voiceModel", "auto") },
                    ...transcription().map((m) => ({
                      valeur: m.id,
                      libelle: m.state === "installed" ? m.name : `${m.name} (à installer)`,
                    })),
                  ]}
                  onChange={(voiceModel) => regler("modèle", { voiceModel })}
                />
              )}
            </Ligne>
            <Ligne nom="Dossier des modèles" refus={refusDe("dossier")}>
              {(l) => (
                <input
                  {...l}
                  class="mono"
                  placeholder={etat()?.modelsDir ?? ""}
                  value={s().modelsDir ?? ""}
                  onChange={(e) => regler("dossier", { modelsDir: e.currentTarget.value.trim() || null })}
                />
              )}
            </Ligne>
          </div>
        </Groupe>
      </Show>

      <Show when={s().voiceEngine !== "off"}>
        <Groupe titre="Dicter" aide="Le bouton du micro, sous la conversation, écrit ce que tu dis dans le champ.">
          <Show when={parBinome()}>
            <Ligne nom="Langue" refus={refusDe("langue")}>
              {(l) => (
                <Choix
                  {...l}
                  label="Voix : langue"
                  valeur={s().voiceLanguage}
                  options={LANGUES}
                  onChange={(voiceLanguage) => regler("langue", { voiceLanguage })}
                />
              )}
            </Ligne>
            <Ligne nom="Envoyer le message aussitôt dicté" refus={refusDe("envoi")}>
              {(l) => (
                <input
                  {...l}
                  type="checkbox"
                  aria-label="Voix : envoi automatique"
                  checked={s().voiceAutoSend}
                  onChange={(e) => regler("envoi", { voiceAutoSend: e.currentTarget.checked })}
                />
              )}
            </Ligne>
          </Show>
          <Ligne nom="Maintenir pour parler" aide={AIDE_RACCOURCI} refus={refusDe("raccourci")}>
            {(l) => (
              <Raccourci
                {...l}
                label="Touche pour parler"
                valeur={s().voiceShortcut}
                onChange={(voiceShortcut) => regler("raccourci", { voiceShortcut })}
              />
            )}
          </Ligne>
        </Groupe>
      </Show>

      <Show when={parBinome()}>
        <Groupe
          titre="Converser"
          aide="Le micro reste ouvert, et chaque demande part quand tu te tais. Une demande dite n'approuve jamais une action sensible."
        >
          {secondes("voicePause", "Silence qui finit une demande (secondes)", "Conversation : silence", 0.3)}
          {secondes("voiceDelay", "Temps pour annuler l'envoi (secondes)", "Conversation : délai", 0)}
          <Ligne nom="Sensibilité du micro" refus={refusDe("sensibilité")}>
            {(l) => (
              <Choix
                {...l}
                label="Conversation : sensibilité"
                valeur={s().voiceSensitivity}
                options={SENSIBILITES}
                onChange={(v) => regler("sensibilité", { voiceSensitivity: v as VoiceSensitivity })}
              />
            )}
          </Ligne>
          <Ligne nom="Si l'agent travaille quand tu parles" refus={refusDe("travail")}>
            {(l) => (
              <Choix
                {...l}
                label="Conversation : pendant le travail"
                valeur={s().voiceBusy}
                options={PENDANT_LE_TRAVAIL}
                onChange={(v) => regler("travail", { voiceBusy: v as VoiceBusy })}
              />
            )}
          </Ligne>
          <Ligne
            nom="Retirer les hésitations avec"
            aide="Un petit modèle local (Ollama, LM Studio…) ; ton texte exact reste sous le message."
            refus={refusDe("condenseur")}
          >
            {(l) => (
              <Choix
                {...l}
                label="Conversation : condenseur"
                valeur={s().voiceCondenser}
                options={[{ valeur: "", libelle: afficher("voiceCondenser", "") }, ...condenseurs(serveurs(), s().voiceCondenser)]}
                onChange={(voiceCondenser) => regler("condenseur", { voiceCondenser })}
              />
            )}
          </Ligne>
        </Groupe>
        <Groupe titre="Phrases qui commandent" aide="Séparées par des virgules.">
          <For each={COMMANDES}>
            {(c) => (
              <Ligne nom={c.libelle} refus={refusDe(c.cle)}>
                {(l) => (
                  <input
                    {...l}
                    value={phrases(s().voiceWords[c.cle])}
                    onChange={(e) => regler(c.cle, { voiceWords: { ...s().voiceWords, [c.cle]: mots(e.currentTarget.value) } })}
                  />
                )}
              </Ligne>
            )}
          </For>
        </Groupe>
      </Show>

      <Show when={s().voiceEngine === "tool"}>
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
          <Show when={erreur()}>
            <p class="error small" role="alert">
              {erreur()}
            </p>
          </Show>
          <ul class="liste-reglages outils-voix">
            <For each={etat()?.tools ?? []} fallback={<li class="liste-vide">Aucun trouvé (VoxType, hyprwhspr, Superwhisper, Hex). Installe-en un, ou choisis « par Binome ».</li>}>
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
      </Show>
    </section>
  );
}
