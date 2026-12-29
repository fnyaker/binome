import "../backend.css";

import { Show, createEffect, createSignal, on } from "solid-js";

import { api } from "../api";
import { type EtatBackend, libelleBackend } from "../backend";
import { tr } from "../langues/langue";

/** Où en est le back-end d'une carte (docs/back-end.md) : ce qu'il affiche, et
 * de quoi le relancer ou l'arrêter. */
export default function BackendCarte(props: {
  class?: string;
  projet: string;
  carte: string;
  etat: EtatBackend;
  onCode?: () => void;
}) {
  const [journal, setJournal] = createSignal("");
  const [refus, setRefus] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  // Le plus récent est à la fin : c'est là qu'on le lit.
  let zone: HTMLPreElement | undefined;
  createEffect(on(journal, () => zone && (zone.scrollTop = zone.scrollHeight)));
  const lire = () => api.carte.backend(props.projet, props.carte).then((v) => setJournal(v.journal), () => {});
  // Il change d'état : son journal dit souvent pourquoi.
  createEffect(on(() => [props.etat.phase, props.etat.raison], lire));
  const faire = async (geste: "relancer" | "arreter") => {
    setRefus(null);
    setOccupe(true);
    try {
      setJournal((await api.carte.gesteBackend(props.projet, props.carte, geste)).journal);
    } catch (e) {
      setRefus((e as Error).message);
    }
    setOccupe(false);
  };
  const tourne = () => ["marche", "preparation", "accord"].includes(props.etat.phase);
  return (
    <div class={`backend-etat small ${props.class ?? ""}`}>
      <p role="status">
        <strong>{libelleBackend(props.etat)}</strong>
        <Show when={props.etat.raison}>
          <span class="backend-raison">{props.etat.raison}</span>
        </Show>
      </p>
      <Show when={props.etat.phase === "accord"}>
        <p class="muted">{tr("La demande t'attend dans la conversation.")}</p>
      </Show>
      <Show when={props.etat.phase === "arrete" && !props.etat.raison}>
        <p class="muted">{tr("Il part dès qu'une page affichée ou un appel en a besoin.")}</p>
      </Show>
      <Show when={journal()}>
        <pre ref={zone} class="backend-journal mono" tabindex="0" aria-label={tr("Journal du back-end")}>{journal()}</pre>
      </Show>
      <Show when={refus()}>
        <p class="error" role="alert">{refus()}</p>
      </Show>
      <div class="backend-gestes">
        <button class="small" disabled={occupe()} onClick={() => faire("relancer")}>
          {tourne() ? tr("Relancer") : tr("Lancer")}
        </button>
        <Show when={tourne()}>
          <button class="small" disabled={occupe()} onClick={() => faire("arreter")}>{tr("Arrêter")}</button>
        </Show>
        <button class="small ghost" onClick={() => void lire()}>{tr("Relire le journal")}</button>
        <Show when={props.onCode}>
          <button class="small ghost" onClick={props.onCode}>{tr("Ouvrir le code")}</button>
        </Show>
      </div>
    </div>
  );
}
