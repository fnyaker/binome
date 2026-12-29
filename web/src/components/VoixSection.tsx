import { For, Show, createResource, createSignal, onCleanup } from "solid-js";

import { Settings, type Speech, VoiceBusy, VoiceEngine, VoiceSensitivity, api } from "../api";
import { condenseurs, mots, phrases } from "../conversation";
import { errorText } from "../dossiers";
import { jouer } from "../hautParleur";
import { LANGUES, LECTURES, MOTEURS_VOIX, PENDANT_LE_TRAVAIL, SENSIBILITES, afficher } from "../heritage";
import { choixDeVoix } from "../lecture";
import { applyProgress, toolHint } from "../voix";
import { AIDE_RACCOURCI, Choix, Nombre, Raccourci } from "./Champs";
import Ligne, { Groupe } from "./Ligne";
import Modeles, { suivreProgression } from "./Modeles";
import { tr } from "../langues/langue";

const COMMANDES = [
  { cle: "stop", libelle: tr("Dire pour arrêter les agents") },
  { cle: "wait", libelle: tr("Dire pour garder la demande ouverte") },
  { cle: "cancel", libelle: tr("Dire pour oublier la demande") },
] as const;

const EXEMPLE = tr("Bonjour ! C'est avec cette voix que je lis les messages.");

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
  const lectures = () => (etat()?.models ?? []).filter((m) => m.usage === "lecture");
  const voix = () => etat()?.voices ?? [];
  const relancer = async () => {
    setScanning(true);
    await agir(() => api.scanVoix());
    setScanning(false);
  };
  // « Essayer » : la phrase d'exemple, avec les réglages du moment.
  const [essai, setEssai] = createSignal<AbortController | null>(null);
  const [echecEssai, setEchecEssai] = createSignal<string | null>(null);
  const essayer = async () => {
    const ici = new AbortController();
    setEssai(ici);
    setEchecEssai(null);
    try {
      await jouer(await api.lireVoix({ texte: EXEMPLE }, ici.signal), ici.signal);
    } catch (e) {
      if (!ici.signal.aborted) setEchecEssai(errorText(e));
    }
    setEssai((e) => (e === ici ? null : e));
  };
  const taire = () => {
    essai()?.abort();
    setEssai(null);
  };
  onCleanup(taire);
  const parBinome = () => s().voiceEngine === "binome";
  const AIDES: Record<VoiceEngine, string> = {
    binome: tr("Ta voix reste sur ce PC."),
    tool: tr("Les modèles, la langue et la conversation continue de Binome ne servent pas."),
    off: tr("« Dicter » et « Converser » disparaissent de la conversation."),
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
        <Ligne nom={tr("Transcription")} aide={AIDES[s().voiceEngine]} refus={refusDe("moteur")}>
          {(l) => (
            <Choix
              {...l}
              label={tr("Voix : transcription")}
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
          titre={tr("Modèles de transcription")}
          aide={
            <Show when={etat()}>
              {(e) => (
                <span role="status">
                  <Show
                    when={e().engines.length > 0}
                    fallback={tr("Ce Binome ne sait pas transcrire lui-même : choisis l'outil de dictée du PC.")}
                  >
                    {pret() ? tr("Prêt, avec {pret}.", { pret: pret() }) : tr("Pas encore prêt : installe un modèle ci-dessous.")}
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
            models={(etat()?.models ?? []).filter((m) => m.usage === "transcription" || m.usage === "vad")}
            onInstall={(id) => agir(() => api.installModel(id))}
            onRemove={(id) => agir(() => api.removeModel(id))}
          />
          <div class="groupe-lignes">
            <Ligne nom={tr("Modèle utilisé")} refus={refusDe("modèle")}>
              {(l) => (
                <Choix
                  {...l}
                  label={tr("Voix : modèle")}
                  valeur={s().voiceModel}
                  options={[
                    { valeur: "auto", libelle: afficher("voiceModel", "auto") },
                    ...transcription().map((m) => ({
                      valeur: m.id,
                      libelle: m.state === "installed" ? m.name : tr("{name} (à installer)", { name: m.name }),
                    })),
                  ]}
                  onChange={(voiceModel) => regler("modèle", { voiceModel })}
                />
              )}
            </Ligne>
            <Ligne nom={tr("Dossier des modèles")} refus={refusDe("dossier")}>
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
        <Groupe titre={tr("Dicter")} aide={tr("Le bouton du micro, sous la conversation, écrit ce que tu dis dans le champ.")}>
          <Show when={parBinome()}>
            <Ligne nom={tr("Langue")} refus={refusDe("langue")}>
              {(l) => (
                <Choix
                  {...l}
                  label={tr("Voix : langue")}
                  valeur={s().voiceLanguage}
                  options={LANGUES}
                  onChange={(voiceLanguage) => regler("langue", { voiceLanguage })}
                />
              )}
            </Ligne>
            <Ligne nom={tr("Envoyer le message aussitôt dicté")} refus={refusDe("envoi")}>
              {(l) => (
                <input
                  {...l}
                  type="checkbox"
                  aria-label={tr("Voix : envoi automatique")}
                  checked={s().voiceAutoSend}
                  onChange={(e) => regler("envoi", { voiceAutoSend: e.currentTarget.checked })}
                />
              )}
            </Ligne>
          </Show>
          <Ligne nom={tr("Maintenir pour parler")} aide={AIDE_RACCOURCI} refus={refusDe("raccourci")}>
            {(l) => (
              <Raccourci
                {...l}
                label={tr("Touche pour parler")}
                valeur={s().voiceShortcut}
                onChange={(voiceShortcut) => regler("raccourci", { voiceShortcut })}
              />
            )}
          </Ligne>
        </Groupe>
      </Show>

      <Show when={parBinome()}>
        <Groupe
          titre={tr("Converser")}
          aide={tr("Le micro reste ouvert, et chaque demande part quand tu te tais. Une demande dite n'approuve jamais une action sensible.")}
        >
          {secondes("voicePause", tr("Silence qui finit une demande (secondes)"), tr("Conversation : silence"), 0.3)}
          {secondes("voiceDelay", tr("Temps pour annuler l'envoi (secondes)"), tr("Conversation : délai"), 0)}
          <Ligne nom={tr("Sensibilité du micro")} refus={refusDe("sensibilité")}>
            {(l) => (
              <Choix
                {...l}
                label={tr("Conversation : sensibilité")}
                valeur={s().voiceSensitivity}
                options={SENSIBILITES}
                onChange={(v) => regler("sensibilité", { voiceSensitivity: v as VoiceSensitivity })}
              />
            )}
          </Ligne>
          <Ligne nom={tr("Si l'agent travaille quand tu parles")} refus={refusDe("travail")}>
            {(l) => (
              <Choix
                {...l}
                label={tr("Conversation : pendant le travail")}
                valeur={s().voiceBusy}
                options={PENDANT_LE_TRAVAIL}
                onChange={(v) => regler("travail", { voiceBusy: v as VoiceBusy })}
              />
            )}
          </Ligne>
          <Ligne
            nom={tr("Lire les réponses à voix haute")}
            aide={tr("Parler les fait taire. Un casque évite que le micro entende la lecture.")}
            refus={refusDe("réponses")}
          >
            {(l) => (
              <input
                {...l}
                type="checkbox"
                aria-label={tr("Conversation : lire les réponses à voix haute")}
                checked={s().voiceReply}
                onChange={(e) => regler("réponses", { voiceReply: e.currentTarget.checked })}
              />
            )}
          </Ligne>
          <Ligne
            nom={tr("Retirer les hésitations avec")}
            aide={tr("Un petit modèle local (Ollama, LM Studio…) ; ton texte exact reste sous le message.")}
            refus={refusDe("condenseur")}
          >
            {(l) => (
              <Choix
                {...l}
                label={tr("Conversation : condenseur")}
                valeur={s().voiceCondenser}
                options={[{ valeur: "", libelle: afficher("voiceCondenser", "") }, ...condenseurs(serveurs(), s().voiceCondenser)]}
                onChange={(voiceCondenser) => regler("condenseur", { voiceCondenser })}
              />
            )}
          </Ligne>
        </Groupe>
        <Groupe titre={tr("Phrases qui commandent")} aide={tr("Séparées par des virgules.")}>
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

      <Groupe
        nu
        titre={tr("Lire à voix haute")}
        aide={
          <span role="status">
            {voix().length > 0
              ? tr("Tout se passe sur ce PC. La lecture s'arrête dès que tu parles ou que tu écris.")
              : tr("Pas encore de voix : installe celle de Binome. Une voix Piper ou un serveur Kokoro de ce PC servent aussi.")}
          </span>
        }
        action={
          <button class="petit discret" disabled={scanning()} onClick={relancer}>
            {scanning() ? tr("Recherche en cours…") : tr("Chercher des voix")}
          </button>
        }
      >
        <Show when={erreur() && !parBinome()}>
          <p class="error small" role="alert">
            {erreur()}
          </p>
        </Show>
        <Modeles
          models={lectures()}
          onInstall={(id) => agir(() => api.installModel(id))}
          onRemove={(id) => agir(() => api.removeModel(id))}
        />
        <div class="groupe-lignes">
          <Ligne nom={tr("Lire les messages")} refus={refusDe("lecture")}>
            {(l) => (
              <Choix
                {...l}
                label={tr("Lecture : quand")}
                valeur={s().speech}
                options={LECTURES}
                onChange={(v) => regler("lecture", { speech: v as Speech })}
              />
            )}
          </Ligne>
          <Ligne nom={tr("Voix qui lit")} aide={tr("Un agent peut avoir la sienne : Réglages du projet, Comportement.")} refus={refusDe("voix") ?? echecEssai()}>
            {(l) => (
              <>
                <Choix
                  {...l}
                  label={tr("Lecture : voix")}
                  valeur={s().speechVoice}
                  options={choixDeVoix(voix(), s().speechVoice)}
                  onChange={(speechVoice) => regler("voix", { speechVoice })}
                />
                <button class="petit" disabled={voix().length === 0} onClick={() => (essai() ? taire() : void essayer())}>
                  {essai() ? tr("Arrêter") : tr("Essayer")}
                </button>
              </>
            )}
          </Ligne>
          <Ligne nom={tr("Vitesse de lecture (%)")} refus={refusDe("vitesse")}>
            {(l) => (
              <Nombre
                {...l}
                label={tr("Lecture : vitesse")}
                min={50}
                max={200}
                valeur={s().speechSpeed}
                onChange={(speechSpeed) => regler("vitesse", { speechSpeed })}
              />
            )}
          </Ligne>
          <Ligne nom={tr("Langue lue")} refus={refusDe("langue lue")}>
            {(l) => (
              <Choix
                {...l}
                label={tr("Lecture : langue")}
                valeur={s().speechLanguage}
                options={LANGUES}
                onChange={(speechLanguage) => regler("langue lue", { speechLanguage })}
              />
            )}
          </Ligne>
        </div>
      </Groupe>

      <Show when={s().voiceEngine === "tool"}>
        <Groupe
          nu
          titre={tr("Outils de dictée du PC")}
          action={
            <button
              class="petit discret"
              disabled={scanning()}
              onClick={relancer}
            >
              {scanning() ? tr("Détection en cours…") : tr("Relancer la détection")}
            </button>
          }
        >
          <Show when={erreur()}>
            <p class="error small" role="alert">
              {erreur()}
            </p>
          </Show>
          <ul class="liste-reglages outils-voix">
            <For each={etat()?.tools ?? []} fallback={<li class="liste-vide">{tr("Aucun trouvé (VoxType, hyprwhspr, Superwhisper, Hex). Installe-en un, ou choisis « par Binome ».")}</li>}>
              {(t) => (
                <li data-id={t.id}>
                  <div class="element-texte">
                    <span class="element-nom">{t.name}</span>
                    <span class="ligne-aide">{toolHint(t)}</span>
                  </div>
                  <span class="chip" classList={{ ready: t.working, failed: !t.working }}>
                    {t.working ? tr("prêt") : t.service === "inactive" ? tr("service arrêté") : tr("injoignable")}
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
