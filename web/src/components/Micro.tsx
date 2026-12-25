import { For, Show, createResource, createSignal, onCleanup, onMount } from "solid-js";

import { VoiceStatus, api } from "../api";
import { errorText } from "../dossiers";
import { REGLAGES_CHANGES, matchesShortcut } from "../securite";
import { MicState, applyProgress, encodeWav, isRelease, micLabel, pickMime, proposals, toolHint, transcriptNote } from "../voix";
import Icone from "./Icone";
import Modeles, { suivreProgression } from "./Modeles";

/** Bouton « Dicter » du champ de la conversation, et la touche « maintenir
 * pour parler ». Le son part au moteur, qui le transcrit sur ce PC ; le texte
 * arrive dans le champ sans être envoyé, sauf réglage contraire. Sans modèle,
 * propose d'en installer un ou d'utiliser l'outil de dictée du PC (voir
 * docs/voix.md). */
export default function Micro(props: {
  projectId: string;
  /** Écrit le texte dicté dans le champ. */
  onText: (text: string) => void;
  /** Envoie le message (envoi automatique). */
  onSend: () => void;
  /** Donne le focus au champ (l'outil du PC y écrit). */
  onFocus: () => void;
}) {
  const [status, { mutate, refetch }] = createResource(() => api.voix(props.projectId));
  const [state, setState] = createSignal<MicState>("idle");
  const [note, setNote] = createSignal<string | null>(null);
  const [propose, setPropose] = createSignal(false);
  let recorder: MediaRecorder | null = null;
  // Relâchée avant que le micro ne soit ouvert : on arrête dès qu'il l'est.
  let relache = false;
  let parTouche = false;
  // Outil du PC déclenché par la touche : la relâcher l'arrête.
  let outilActif: string | null = null;

  suivreProgression((p) => {
    const st = status();
    if (!st) return;
    mutate({ ...st, models: applyProgress(st.models, p) });
    if (p.state === "installed") {
      refetch();
      setPropose(false);
      setNote("Modèle installé : tu peux dicter.");
    }
  });

  const transcrire = async (blob: Blob, st: VoiceStatus) => {
    setState("busy");
    try {
      const ctx = new AudioContext();
      const audio = await ctx.decodeAudioData(await blob.arrayBuffer());
      void ctx.close();
      const channels = Array.from({ length: audio.numberOfChannels }, (_, i) => audio.getChannelData(i));
      const t = await api.transcribe(encodeWav(channels, audio.sampleRate), props.projectId);
      const pourquoi = transcriptNote(t);
      setNote(pourquoi);
      if (pourquoi === null) {
        props.onText(t.text);
        if (st.settings.autoSend) props.onSend();
      }
    } catch (e) {
      setNote(`Transcription impossible : ${errorText(e)}`);
      // 409 : le modèle a disparu ; l'état dira quoi proposer.
      await refetch();
    } finally {
      setState("idle");
    }
  };

  const enregistrer = async (st: VoiceStatus) => {
    setState("recording");
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      const mimeType = pickMime((m) => MediaRecorder.isTypeSupported(m));
      const rec = new MediaRecorder(stream, mimeType ? { mimeType } : undefined);
      const morceaux: Blob[] = [];
      rec.ondataavailable = (e) => morceaux.push(e.data);
      rec.onstop = () => {
        for (const t of stream.getTracks()) t.stop();
        recorder = null;
        void transcrire(new Blob(morceaux, { type: rec.mimeType }), st);
      };
      rec.start();
      recorder = rec;
      if (relache) rec.stop();
    } catch (e) {
      setState("idle");
      setNote(`Micro inaccessible : ${errorText(e)}`);
    }
  };

  /** Le bouton, ou la touche pressée : enregistre, propose, ou déclenche l'outil. */
  const demarrer = async () => {
    if (state() !== "idle") return;
    setNote(null);
    relache = false;
    const st = await refetch();
    if (!st) return;
    const action = st.action;
    if (action.kind === "record") await enregistrer(st);
    else if (action.kind === "propose") setPropose(true);
    else if (action.kind === "tool") {
      const tool = st.tools.find((t) => t.id === action.tool);
      props.onFocus();
      if (tool) setNote(toolHint(tool));
      if (tool?.controllable) {
        try {
          await api.toggleTool(action.tool);
          if (parTouche) outilActif = action.tool;
        } catch (e) {
          setNote(`${tool.name} : ${errorText(e)}`);
        }
      }
    }
  };
  const arreter = () => {
    relache = true;
    if (outilActif !== null) {
      void api.toggleTool(outilActif).catch((e) => setNote(errorText(e)));
      outilActif = null;
    }
    if (recorder?.state === "recording") recorder.stop();
  };

  const shortcut = () => status()?.settings.shortcut ?? "";
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.repeat || !matchesShortcut(e, shortcut())) return;
    e.preventDefault();
    parTouche = true;
    void demarrer();
  };
  const onKeyUp = (e: KeyboardEvent) => {
    if (!parTouche || !isRelease(e, shortcut())) return;
    parTouche = false;
    arreter();
  };
  const onSettings = () => void refetch();
  onMount(() => {
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener(REGLAGES_CHANGES, onSettings);
  });
  onCleanup(() => {
    window.removeEventListener("keydown", onKeyDown);
    window.removeEventListener("keyup", onKeyUp);
    window.removeEventListener(REGLAGES_CHANGES, onSettings);
    if (recorder?.state === "recording") recorder.stop();
  });

  const outils = () => (status()?.tools ?? []).filter((t) => t.working);
  return (
    <Show when={status() && status()!.action.kind !== "off"}>
      <button
        class="micro icon"
        classList={{ recording: state() === "recording" }}
        aria-label={micLabel(state())}
        aria-pressed={state() === "recording"}
        aria-keyshortcuts={shortcut().replace(/Ctrl/, "Control")}
        title={`${micLabel(state())} (maintenir ${shortcut()})`}
        disabled={state() === "busy"}
        onClick={() => (state() === "recording" ? arreter() : void demarrer())}
      >
        <Icone nom={state() === "recording" ? "stop" : "micro"} />
      </button>
      <Show when={state() === "busy"}>
        <span class="micro-etat muted small">Transcription…</span>
      </Show>
      <Show when={note()}>
        <span class="micro-note muted small" role="status">
          {note()}
        </span>
      </Show>
      <Show when={propose()}>
        <div class="micro-proposition" role="dialog" aria-label="Installer un modèle de transcription">
          <p class="small">
            Aucun modèle de transcription n'est installé. Binome en télécharge un une fois, puis transcrit sur ce PC,
            sans Internet.
          </p>
          <Modeles
            models={proposals(status()?.models ?? [])}
            onInstall={(id) => void api.installModel(id).catch((e) => setNote(errorText(e)))}
            onRemove={(id) => void api.removeModel(id).catch((e) => setNote(errorText(e)))}
          />
          <Show when={outils().length > 0}>
            <p class="small">
              Ou utilise l'outil de dictée du PC (pour qu'il serve toujours : Réglages, Voix, « par l'outil de dictée du
              PC ») :
            </p>
            <ul class="outils-voix">
              <For each={outils()}>
                {(t) => (
                  <li class="small">
                    <span class="muted">{toolHint(t)}</span>{" "}
                    <Show when={t.controllable}>
                      <button
                        class="link small"
                        onClick={() => {
                          props.onFocus();
                          void api.toggleTool(t.id).catch((e) => setNote(`${t.name} : ${errorText(e)}`));
                        }}
                      >
                        Dicter avec {t.name}
                      </button>
                    </Show>
                  </li>
                )}
              </For>
            </ul>
          </Show>
          <button class="link small" onClick={() => setPropose(false)}>
            Fermer
          </button>
        </div>
      </Show>
    </Show>
  );
}
