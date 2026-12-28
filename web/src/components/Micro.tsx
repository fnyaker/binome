import { Show, createEffect, createResource, createSignal, on, onCleanup, onMount } from "solid-js";
import { Portal } from "solid-js/web";

import { VoiceStatus, api } from "../api";
import { type Dictee, garder, jeter, lister, vider } from "../attente";
import { errorText } from "../dossiers";
import { etroite } from "../ecran";
import { appelee, microTenu, propose, setAppelee, setPropose, tenirMicro } from "../micro";
import { REGLAGES_CHANGES, matchesShortcut } from "../securite";
import {
  APPUI_LONG,
  RIEN_ENTENDU,
  duree,
  enAttente,
  encodeWav,
  erreurMicro,
  horsLigne,
  isRelease,
  pickMime,
  toolHint,
  transcriptNote,
} from "../voix";
import Icone from "./Icone";
import PropositionModele from "./PropositionModele";
import { tr } from "../langues/langue";

/** Réseau coupé : on réessaie à ce rythme, en ms. */
const REESSAI = 5000;

/** Le dernier état connu de chaque projet : replier ou rouvrir le fil ne fait
 * pas attendre la touche. */
const connus = new Map<string, VoiceStatus>();
const lireVoix = async (projet: string) => {
  const etat = await api.voix(projet);
  connus.set(projet, etat);
  return etat;
};

/** Bouton « Dicter » du champ de la conversation, et la touche « maintenir
 * pour parler ». Un appui court enregistre jusqu'au suivant, un appui maintenu
 * tant qu'il dure. Le son est gardé sur l'appareil jusqu'à sa transcription ;
 * le texte arrive dans le champ sans être envoyé, sauf réglage contraire (voir
 * docs/voix.md). */
export default function Micro(props: {
  projectId: string;
  /** Où montrer l'état : au-dessus du champ. */
  place: HTMLElement;
  /** Écrit le texte dicté dans le champ. */
  onText: (text: string) => void;
  /** Envoie le message (envoi automatique). */
  onSend: () => void;
  /** Donne le focus au champ (l'outil du PC y écrit). */
  onFocus: () => void;
}) {
  // Hors ligne, le dernier état connu sert : on enregistre quand même.
  const [status, { refetch }] = createResource<VoiceStatus | undefined>(
    (_, { value }) => lireVoix(props.projectId).catch(() => value),
    { initialValue: connus.get(props.projectId) },
  );
  const [enregistre, setEnregistre] = createSignal(false);
  const [secondes, setSecondes] = createSignal(0);
  const [transcrit, setTranscrit] = createSignal(0);
  const [note, setNote] = createSignal<string | null>(null);
  /** Les dictées gardées, et si c'est le réseau qui les retient. */
  const [gardees, setGardees] = createSignal(0);
  const [coupe, setCoupe] = createSignal(false);
  let recorder: MediaRecorder | null = null;
  let horloge: ReturnType<typeof setInterval> | undefined;
  // Relâchée avant que le micro ne soit ouvert : il n'y a rien à garder.
  let relache = false;
  let annulee = false;
  let parTouche = false;
  let parti = false;
  // Outil du PC déclenché en maintenant : relâcher l'arrête.
  let outilActif: string | null = null;
  // La dictée qui part toute seule si le réglage le veut : la dernière dite.
  // Une dictée revenue du réseau attend une relecture.
  let directe: string | null = null;
  // Réessayer dès la fin de l'essai en cours.
  let rappel = false;

  const compter = async () => {
    const n = await lister(props.projectId).then((l) => l.length, () => 0);
    if (!parti) setGardees(n);
  };

  const transcrire = async (son: Blob, envoyer: boolean, faite: () => Promise<void>) => {
    let audio: AudioBuffer;
    try {
      // À 16 kHz, ce que lisent les modèles : trois fois moins à envoyer.
      audio = await new OfflineAudioContext(1, 1, 16_000).decodeAudioData(await son.arrayBuffer());
    } catch {
      // Un son vide ou coupé net : le garder n'y changerait rien.
      await faite();
      setNote(RIEN_ENTENDU);
      return;
    }
    const canaux = Array.from({ length: audio.numberOfChannels }, (_, i) => audio.getChannelData(i));
    const t = await api.transcribe(encodeWav(canaux, audio.sampleRate), props.projectId);
    // Le projet s'est fermé entre-temps : la dictée attend son retour.
    if (parti) return;
    await faite();
    const pourquoi = transcriptNote(t);
    setNote(pourquoi);
    if (pourquoi !== null) return;
    props.onText(t.text);
    if (envoyer) props.onSend();
  };

  /** Transcrit tout ce qui attend, dans l'ordre. */
  const partir = async () => {
    setTranscrit((n) => n + 1);
    try {
      await vider(props.projectId, async (d: Dictee) => {
        if (parti) return;
        const envoyer = d.cle === directe && !!status()?.settings.autoSend;
        await transcrire(d.son, envoyer, () => jeter(d.cle));
      });
      setCoupe(false);
    } catch (e) {
      echec(e);
    } finally {
      directe = null;
      await compter();
      setTranscrit((n) => n - 1);
      // Le réseau est revenu pendant un essai déjà perdu.
      if (rappel && !parti) {
        rappel = false;
        revenu();
      }
    }
  };
  const echec = (e: unknown) => {
    setCoupe(horsLigne(e));
    if (horsLigne(e)) return setNote(null);
    setNote(tr("Transcription impossible : {erreur}", { erreur: errorText(e) }));
    // 409 : le modèle a disparu.
    if (e instanceof Error && e.message.startsWith("409 ")) setPropose("dicter");
  };

  /** Une dictée finie : gardée d'abord, transcrite ensuite. */
  const recueillir = async (son: Blob) => {
    try {
      directe = await garder(props.projectId, son);
    } catch {
      // Le navigateur ne garde rien (navigation privée, disque plein).
      setTranscrit((n) => n + 1);
      await transcrire(son, !!status()?.settings.autoSend, async () => {}).catch(echec);
      setTranscrit((n) => n - 1);
      return;
    }
    await partir();
  };

  const enregistrer = async () => {
    tenirMicro("dictee");
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      const lacher = () => {
        for (const t of stream.getTracks()) t.stop();
        tenirMicro(null);
      };
      if (relache || parti) {
        lacher();
        setNote(tr("Le micro est prêt : appuie de nouveau, et parle."));
        return;
      }
      const mimeType = pickMime((m) => MediaRecorder.isTypeSupported(m));
      const rec = new MediaRecorder(stream, mimeType ? { mimeType } : undefined);
      const morceaux: Blob[] = [];
      rec.ondataavailable = (e) => morceaux.push(e.data);
      rec.onstop = () => {
        lacher();
        clearInterval(horloge);
        recorder = null;
        setEnregistre(false);
        if (!annulee) void recueillir(new Blob(morceaux, { type: rec.mimeType }));
      };
      annulee = false;
      rec.start();
      recorder = rec;
      setSecondes(0);
      const debut = Date.now();
      horloge = setInterval(() => setSecondes((Date.now() - debut) / 1000), 500);
      setEnregistre(true);
    } catch (e) {
      tenirMicro(null);
      setNote(erreurMicro(e));
    }
  };

  /** Le bouton, ou la touche pressée : enregistre, propose, ou déclenche l'outil. */
  const demarrer = async () => {
    if (enregistre() || microTenu() !== null) return;
    setNote(null);
    relache = false;
    // Prêt : le micro s'ouvre sans attendre le PC, qui est peut-être injoignable.
    const st = status()?.action.kind === "record" ? status() : await refetch();
    if (!st) return setNote(tr("Le PC ne répond pas : réessaie dans un instant."));
    const action = st.action;
    if (action.kind === "record") await enregistrer();
    else if (action.kind === "propose") setPropose("dicter");
    else if (action.kind === "tool") {
      const tool = st.tools.find((t) => t.id === action.tool);
      props.onFocus();
      if (tool) setNote(toolHint(tool));
      if (tool?.controllable) {
        try {
          await api.toggleTool(action.tool);
          outilActif = action.tool;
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
  const annuler = () => {
    annulee = true;
    arreter();
  };
  const toutJeter = async () => {
    for (const d of await lister(props.projectId)) await jeter(d.cle);
    setNote(null);
    await compter();
  };

  const shortcut = () => status()?.settings.shortcut ?? "";
  const onKeyDown = (e: KeyboardEvent) => {
    if (enregistre() && e.key === "Escape") return annuler();
    // Déjà pris : le champ des réglages qui choisit cette touche.
    if (e.repeat || e.defaultPrevented || !matchesShortcut(e, shortcut())) return;
    e.preventDefault();
    parTouche = true;
    void demarrer();
  };
  const finTouche = () => {
    if (!parTouche) return;
    parTouche = false;
    arreter();
  };
  const onKeyUp = (e: KeyboardEvent) => isRelease(e, shortcut()) && finTouche();

  // Au doigt ou à la souris : court, on enregistre jusqu'au prochain appui ;
  // maintenu, jusqu'au relâchement. Un clic sans pointeur vient du clavier.
  let appui: { a: number; arrete: boolean } | null = null;
  const onPointerDown = (e: PointerEvent & { currentTarget: HTMLElement }) => {
    if (e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    appui = { a: e.timeStamp, arrete: enregistre() };
    if (!enregistre()) void demarrer();
  };
  const onPointerUp = (e: PointerEvent) => {
    if (appui && (appui.arrete || e.timeStamp - appui.a > APPUI_LONG)) arreter();
  };
  const onClick = () => {
    if (appui) appui = null;
    else if (enregistre()) arreter();
    else void demarrer();
  };

  const onSettings = () => void refetch();
  const revenu = () => gardees() > 0 && transcrit() === 0 && void partir();
  const enLigne = () => {
    if (transcrit() > 0) rappel = true;
    else revenu();
  };
  const reessai = setInterval(() => {
    if (coupe()) revenu();
    else if (!status()) void refetch();
  }, REESSAI);
  // Ce qui attendait depuis la dernière fois, dès que la transcription est prête.
  createEffect(on(() => status()?.action.kind, (k) => k === "record" && void compter().then(revenu)));
  onMount(() => {
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    // La fenêtre perd le clavier : on ne verra pas la touche se relâcher.
    window.addEventListener("blur", finTouche);
    window.addEventListener("online", enLigne);
    window.addEventListener(REGLAGES_CHANGES, onSettings);
    // La touche a rouvert le fil (`AppelDuMicro`) : c'est elle qui dicte.
    const par = appelee();
    if (!par) return;
    setAppelee(null);
    parTouche = par === "touche";
    // Un instant plus tard : l'état de la voix ne se relit pas pendant sa
    // première lecture.
    queueMicrotask(() => void demarrer());
  });
  onCleanup(() => {
    parti = true;
    clearInterval(reessai);
    clearInterval(horloge);
    window.removeEventListener("keydown", onKeyDown);
    window.removeEventListener("keyup", onKeyUp);
    window.removeEventListener("blur", finTouche);
    window.removeEventListener("online", enLigne);
    window.removeEventListener(REGLAGES_CHANGES, onSettings);
    setPropose(null);
    if (recorder?.state === "recording") recorder.stop();
  });

  return (
    <Show when={status() && status()!.action.kind !== "off"}>
      <button
        class="micro icon"
        classList={{ recording: enregistre() }}
        aria-label={enregistre() ? tr("Arrêter la dictée") : tr("Dicter")}
        aria-pressed={enregistre()}
        aria-keyshortcuts={shortcut().replace(/Ctrl/, "Control")}
        title={
          enregistre()
            ? tr("Arrêter la dictée")
            : tr("Dicter : ce que tu dis s'écrit dans le champ. Appuie, ou maintiens ({shortcut}).", { shortcut: shortcut() })
        }
        disabled={microTenu() === "conversation"}
        onPointerDown={onPointerDown}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerUp}
        onContextMenu={(e) => e.preventDefault()}
        onClick={onClick}
      >
        <Icone nom={enregistre() ? "stop" : "micro"} />
        {/* Sur téléphone, le bouton est grand et dit comment s'en servir. */}
        <Show when={etroite()}>
          <span class="micro-geste" aria-hidden="true">
            {enregistre() ? tr("Arrêter") : tr("Dicter")}
            <small>{enregistre() ? tr("ou relâche") : tr("ou maintiens")}</small>
          </span>
        </Show>
      </button>
      <Portal mount={props.place}>
        <Show when={enregistre()}>
          <div class="micro-ligne micro-etat">
            <span class="conversation-etat" data-parle="true" role="status">
              <span class="dot" aria-hidden="true" />
              {status()!.settings.autoSend ? tr("J'écoute. Le message partira aussitôt.") : tr("J'écoute. Le texte ira dans le champ.")}
            </span>
            <span class="mono small">{duree(secondes())}</span>
            <button class="ghost small" title={tr("Échap")} onClick={annuler}>{tr("Annuler")}</button>
          </div>
        </Show>
        <Show when={transcrit() > 0 && !coupe()}>
          <p class="micro-note muted small" role="status">{tr("Transcription en cours…")}</p>
        </Show>
        <Show when={gardees() > 0 && (coupe() || transcrit() === 0)}>
          <div class="micro-ligne micro-attente">
            <span class="small" role="status">
              {enAttente(gardees(), coupe())}
            </span>
            <button class="ghost small" disabled={transcrit() > 0} onClick={() => void partir()}>{tr("Réessayer")}</button>
            <button class="ghost small" disabled={transcrit() > 0} onClick={() => void toutJeter()}>{tr("Jeter")}</button>
          </div>
        </Show>
        {/* Le mot de la fin attend la fin : jamais deux annonces à la fois. */}
        <Show when={(transcrit() === 0 || coupe()) && note()}>
          <p class="micro-note muted small" role="status">
            {note()}
          </p>
        </Show>
      </Portal>
      <Show when={propose() === "dicter"}>
        <PropositionModele
          projectId={props.projectId}
          but="dicter"
          onFocus={props.onFocus}
          onFermer={() => setPropose(null)}
          onPret={() => {
            setPropose(null);
            void refetch();
            if (gardees() > 0) void partir();
            else setNote(tr("Modèle installé : tu peux dicter."));
          }}
        />
      </Show>
    </Show>
  );
}

/** Le fil est replié : la touche « maintenir pour parler » le rouvre, et la
 * dictée commence aussitôt. */
export function AppelDuMicro(props: { projectId: string; onOuvrir: () => void }) {
  const [status, { refetch }] = createResource<VoiceStatus | undefined>(
    (_, { value }) => lireVoix(props.projectId).catch(() => value),
    { initialValue: connus.get(props.projectId) },
  );
  const onKeyDown = (e: KeyboardEvent) => {
    const st = status();
    if (!st || st.action.kind === "off" || e.repeat || e.defaultPrevented || !matchesShortcut(e, st.settings.shortcut)) return;
    e.preventDefault();
    setAppelee("touche");
    props.onOuvrir();
  };
  const relire = () => void refetch();
  onMount(() => {
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener(REGLAGES_CHANGES, relire);
  });
  onCleanup(() => {
    window.removeEventListener("keydown", onKeyDown);
    window.removeEventListener(REGLAGES_CHANGES, relire);
  });
  return null;
}
