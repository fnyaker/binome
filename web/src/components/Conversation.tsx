import { For, Show, createEffect, createMemo, createResource, createSignal, onCleanup, onMount } from "solid-js";
import { Portal } from "solid-js/web";

import { type VoiceStatus, api } from "../api";
import { type Evenement, type Mode, DEPART, adresse, appliquer, delai, enCours, fermeture, libelle, premierMot } from "../conversation";
import { type MicroOuvert, microTenu, ouvrirMicro, propose, setPropose, tenirMicro } from "../micro";
import { REGLAGES_CHANGES } from "../securite";
import type { ProjectSync } from "../sync";
import { erreurMicro } from "../voix";
import Icone from "./Icone";
import type { Lecture } from "./Lecture";
import PropositionModele from "./PropositionModele";
import { tr } from "../langues/langue";

const MODES: { valeur: Mode; libelle: string; aide: string }[] = [
  { valeur: "demander", libelle: tr("Demander"), aide: tr("Chaque demande part à l'agent.") },
  { valeur: "noter", libelle: tr("Noter"), aide: tr("Chaque phrase va dans la carte Idées, sans rien lancer.") },
];

/** Sans parole après ce temps, le micro est peut-être coupé (ms). */
const SILENCE = 10_000;

/** Bouton « Converser » du champ de la conversation : le micro reste ouvert,
 * chaque demande part quand tu te tais (docs/conversation-vocale.md). */
export default function Conversation(props: {
  sync: ProjectSync;
  canal: string;
  /** Où montrer la conversation : au-dessus du champ. */
  place: HTMLElement;
  /** Une demande transcrite qui n'est pas partie revient dans le champ. */
  onReste: (texte: string) => void;
  /** Lire les réponses, et se taire quand l'humain parle. */
  lecture: Lecture;
}) {
  const [status, { refetch }] = createResource<VoiceStatus | undefined>((_, { value }) =>
    api.voix(props.sync.projectId).catch(() => value),
  );
  const [muet, setMuet] = createSignal(false);
  let attenteParole: ReturnType<typeof setTimeout> | undefined;
  const [ouverte, setOuverte] = createSignal(false);
  const [vu, setVu] = createSignal(DEPART);
  const [mode, setMode] = createSignal<Mode>("demander");
  const [ennui, setEnnui] = createSignal<string | null>(null);
  const [envoi, setEnvoi] = createSignal(0);
  const [premier, setPremier] = createSignal<number | null>(null);
  let ws: WebSocket | null = null;
  let micro: MicroOuvert | null = null;
  let bouton: HTMLButtonElement | undefined;

  const dire = (v: object) => {
    if (ws?.readyState === WebSocket.OPEN) ws.send(JSON.stringify(v));
  };

  const fermer = () => {
    clearTimeout(attenteParole);
    if (ouverte()) tenirMicro(null);
    micro?.fermer();
    micro = null;
    const s = ws;
    ws = null;
    s?.close();
    setOuverte(false);
    props.lecture.setParole(false);
    if (props.lecture.reponses()) props.lecture.setReponses(false);
  };

  /** Ferme sans perdre ce qui est transcrit et pas parti. */
  const rendre = (coupee: boolean) => {
    const { texte, avis } = fermeture(vu(), coupee);
    setEnnui(avis);
    fermer();
    if (texte !== "") props.onReste(texte);
  };

  /** Le micro se ferme ; ce qui est dit finit de partir. */
  const finir = () => {
    micro?.fermer();
    micro = null;
    if (!vu().prete) fermer();
    else dire({ type: "fin" });
    bouton?.focus();
  };

  const recevoir = (e: Evenement) => {
    if (e.type === "envoyee") {
      setEnvoi(performance.now());
      setPremier(null);
    }
    setVu((v) => appliquer(v, e));
    if (e.type === "arret") props.lecture.arreter();
    if (e.type === "pret") attenteParole = setTimeout(() => setMuet(true), SILENCE);
    if (vu().parle) {
      clearTimeout(attenteParole);
      setMuet(false);
    }
    if (vu().finie) rendre(false);
  };

  const ouvrir = async () => {
    setEnnui(null);
    const st = await refetch();
    if (!st) return setEnnui(tr("Le PC ne répond pas : réessaie dans un instant."));
    if (st.action.kind !== "record") return setPropose("converser");
    if (microTenu() !== null) return;
    tenirMicro("conversation");
    setMuet(false);
    setVu(DEPART);
    setOuverte(true);
    if (st.settings.reply) props.lecture.setReponses(true);
    try {
      let prise: WebSocket | null = null;
      const m = await ouvrirMicro(
        (son) => prise?.readyState === WebSocket.OPEN && prise.send(son),
        () => {
          setEnnui(tr("Le micro s'est arrêté."));
          finir();
        },
      );
      // Fermée pendant que le navigateur demandait la permission.
      if (!ouverte()) return m.fermer();
      micro = m;
      const s = new WebSocket(adresse(props.sync.projectId));
      ws = s;
      const { id, name } = props.sync.actor;
      s.onopen = () => {
        s.send(JSON.stringify({ type: "bonjour", id, nom: name, canal: props.canal, frequence: m.frequence, mode: mode() }));
        prise = s;
      };
      s.onmessage = (e) => ws === s && recevoir(JSON.parse(e.data as string));
      s.onclose = () => ws === s && rendre(true);
    } catch (e) {
      setEnnui(erreurMicro(e));
      fermer();
    }
  };

  // La demande va à l'onglet où la conversation s'est ouverte.
  let canal = props.canal;
  createEffect(() => {
    if (props.canal === canal) return;
    canal = props.canal;
    if (ouverte()) finir();
  });
  createEffect(() => {
    const d = vu().derniere;
    if (d && premier() === null && premierMot(props.sync.chat().messages, d.message)) setPremier(performance.now() - envoi());
  });

  // Parler fait taire la lecture ; le moteur sait ce qui se lit, pour ne pas
  // prendre l'écho des haut-parleurs pour une demande (docs/lecture.md).
  createEffect(() => props.lecture.setParole(ouverte() && vu().parle));
  const lue = createMemo(() => props.lecture.enCours()?.phrase ?? null);
  const prete = createMemo(() => ouverte() && vu().prete);
  createEffect(() => {
    const texte = lue();
    if (prete()) dire({ type: "lecture", texte });
  });

  // La dictée sert : l'avis d'avant ne dit plus rien d'utile.
  createEffect(() => microTenu() === "dictee" && setEnnui(null));

  const relire = () => void refetch();
  onMount(() => window.addEventListener(REGLAGES_CHANGES, relire));
  onCleanup(() => {
    window.removeEventListener(REGLAGES_CHANGES, relire);
    // Le panneau se replie : le micro se ferme, la demande va dans le champ.
    if (ouverte()) rendre(false);
  });

  return (
    <Show when={status.latest?.settings.engine === "binome"}>
      <button
        ref={bouton}
        class="converser icon"
        classList={{ recording: ouverte() }}
        aria-label={ouverte() ? tr("Fermer le micro") : tr("Converser")}
        aria-pressed={ouverte()}
        disabled={microTenu() === "dictee"}
        title={tr("Converser : le micro reste ouvert, chaque demande part seule quand tu te tais")}
        onClick={() => (ouverte() ? finir() : void ouvrir())}
      >
        <Icone nom={ouverte() ? "stop" : "voix"} />
      </button>
      <Show when={ennui()}>
        <Portal mount={props.place}>
          <p class="micro-note muted small" role="status">
            {ennui()}
          </p>
        </Portal>
      </Show>
      <Show when={propose() === "converser"}>
        <PropositionModele
          projectId={props.sync.projectId}
          but="converser"
          onFermer={() => setPropose(null)}
          onPret={() => {
            setPropose(null);
            setEnnui(tr("Modèle installé : tu peux converser."));
          }}
        />
      </Show>
      <Show when={ouverte()}>
        <Portal mount={props.place}>
          <section class="conversation" aria-label={tr("Conversation vocale")}>
            <div class="conversation-tete">
              <span class="conversation-etat" data-parle={vu().parle} role="status">
                <span class="dot" aria-hidden="true" />
                {libelle(vu())}
              </span>
              <div class="conversation-modes" role="group" aria-label={tr("Que faire de ce que je dis")}>
                <For each={MODES}>
                  {(m) => (
                    <button
                      class="ghost small"
                      title={m.aide}
                      aria-pressed={mode() === m.valeur}
                      onClick={() => {
                        setMode(m.valeur);
                        dire({ type: "mode", mode: m.valeur });
                      }}
                    >
                      {m.libelle}
                    </button>
                  )}
                </For>
              </div>
            </div>
            <p class="conversation-texte">{vu().texte ?? (vu().brut || <span class="muted">{tr("Dis ta demande, puis tais-toi : elle part seule.")}</span>)}</p>
            <Show when={vu().texte !== null && vu().delai}>
              <div class="conversation-delai" aria-hidden="true" style={{ "animation-duration": `${vu().delai}ms` }} />
            </Show>
            <div class="conversation-actions">
              <Show when={status.latest?.settings.speech !== "off"}>
                <button
                  class="ghost small conversation-lire"
                  aria-pressed={props.lecture.reponses()}
                  title={tr("Lire les réponses à voix haute ; parler les fait taire")}
                  onClick={() => props.lecture.setReponses(!props.lecture.reponses())}
                >
                  <Icone nom="lecture" taille={14} />
                  {tr("Lire les réponses")}
                </button>
              </Show>
              <button class="ghost small" disabled={!enCours(vu())} onClick={() => dire({ type: "annuler" })}>{tr("Annuler")}</button>
              <button class="small" disabled={!enCours(vu())} onClick={() => dire({ type: "envoyer" })}>
                {mode() === "noter" ? tr("Noter maintenant") : tr("Envoyer maintenant")}
              </button>
            </div>
            <Show when={muet()}>
              <p class="small" role="status">{tr("Je n'entends rien. Vérifie que le bon micro est choisi dans le navigateur, et qu'il n'est pas coupé.")}</p>
            </Show>
            <Show when={vu().avis}>
              <p class="error small" role="alert">
                {vu().avis}
              </p>
            </Show>
            <Show when={vu().fait}>
              <p class="small" role="status">
                {vu().fait}
              </p>
            </Show>
            <Show when={vu().derniere}>{(d) => <p class="muted small conversation-mesure">{delai(d().etapes, premier())}</p>}</Show>
          </section>
        </Portal>
      </Show>
    </Show>
  );
}
