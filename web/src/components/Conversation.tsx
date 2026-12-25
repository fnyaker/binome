import { For, Show, createEffect, createResource, createSignal, onCleanup, onMount } from "solid-js";
import { Portal } from "solid-js/web";

import { api } from "../api";
import { type Evenement, type Mode, DEPART, adresse, appliquer, delai, enCours, fermeture, libelle, premierMot } from "../conversation";
import { errorText } from "../dossiers";
import { type MicroOuvert, ouvrirMicro } from "../micro";
import { REGLAGES_CHANGES } from "../securite";
import type { ProjectSync } from "../sync";
import Icone from "./Icone";

const MODES: { valeur: Mode; libelle: string; aide: string }[] = [
  { valeur: "demander", libelle: "Demander", aide: "Chaque demande part à l'agent." },
  { valeur: "noter", libelle: "Noter", aide: "Chaque phrase va dans la carte Idées, sans rien lancer." },
];

/** Bouton « Converser » du champ de la conversation : le micro reste ouvert,
 * chaque demande part quand tu te tais (docs/conversation-vocale.md). */
export default function Conversation(props: {
  sync: ProjectSync;
  canal: string;
  /** Où montrer la conversation : au-dessus du champ. */
  place: HTMLElement;
  /** Une demande transcrite qui n'est pas partie revient dans le champ. */
  onReste: (texte: string) => void;
}) {
  const [status, { refetch }] = createResource(() => api.voix(props.sync.projectId));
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
    micro?.fermer();
    micro = null;
    const s = ws;
    ws = null;
    s?.close();
    setOuverte(false);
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
    if (vu().finie) rendre(false);
  };

  const ouvrir = async () => {
    setEnnui(null);
    const st = await refetch();
    if (st?.action.kind !== "record") {
      setEnnui("Il faut un modèle de transcription : clique d'abord sur « Dicter » pour en installer un.");
      return;
    }
    setVu(DEPART);
    setOuverte(true);
    try {
      let prise: WebSocket | null = null;
      const m = await ouvrirMicro(
        (son) => prise?.readyState === WebSocket.OPEN && prise.send(son),
        () => {
          setEnnui("Le micro s'est arrêté.");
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
      setEnnui(`Micro inaccessible : ${errorText(e)}`);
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
        aria-label="Conversation vocale"
        aria-pressed={ouverte()}
        title="Conversation vocale : parle, chaque demande part quand tu te tais"
        onClick={() => (ouverte() ? finir() : void ouvrir())}
      >
        <Icone nom={ouverte() ? "stop" : "voix"} />
      </button>
      <Show when={ennui()}>
        <span class="micro-note muted small" role="status">
          {ennui()}
        </span>
      </Show>
      <Show when={ouverte()}>
        <Portal mount={props.place}>
          <section class="conversation" aria-label="Conversation vocale">
            <div class="conversation-tete">
              <span class="conversation-etat" data-parle={vu().parle} role="status">
                <span class="dot" aria-hidden="true" />
                {libelle(vu())}
              </span>
              <div class="conversation-modes" role="group" aria-label="Que faire de ce que je dis">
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
            <p class="conversation-texte">{vu().texte ?? (vu().brut || <span class="muted">Dis ta demande, puis tais-toi.</span>)}</p>
            <Show when={vu().texte !== null && vu().delai}>
              <div class="conversation-delai" aria-hidden="true" style={{ "animation-duration": `${vu().delai}ms` }} />
            </Show>
            <div class="conversation-actions">
              <button class="ghost small" disabled={!enCours(vu())} onClick={() => dire({ type: "annuler" })}>
                Annuler
              </button>
              <button class="small" disabled={!enCours(vu())} onClick={() => dire({ type: "envoyer" })}>
                {mode() === "noter" ? "Noter maintenant" : "Envoyer maintenant"}
              </button>
            </div>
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
