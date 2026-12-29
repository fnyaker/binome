import { For, Show, createSignal, onCleanup } from "solid-js";

import type { ArretMachine as Arret } from "../api";
import { vueArret } from "../machines";
import { tr } from "../langues/langue";

/** Un PC qui rend son travail avant de s'éteindre : où il en est, et ce que
 * l'humain peut y faire (docs/eteindre.md). */
export default function ArretMachine(props: {
  nom: string;
  /** « PC » ou « worker ». */
  sorte: string;
  arret: Arret;
  occupe: boolean;
  /** Réessayer, ou `forcer` : se passer de ce qui bloque. */
  insister: (forcer: boolean) => void;
  renoncer: () => void;
}) {
  const [maintenant, setMaintenant] = createSignal(Date.now());
  const horloge = setInterval(() => setMaintenant(Date.now()), 1000);
  onCleanup(() => clearInterval(horloge));
  const vue = () => vueArret(props.arret, props.sorte, maintenant());
  return (
    <div class="machines-arret">
      <p role={vue().bloque ? "alert" : "status"} classList={{ error: vue().bloque, "machines-pret": vue().pret }}>
        {vue().texte}
      </p>
      <Show when={vue().restes.length > 0}>
        <p class="muted small">{tr("Reste sur ce {sorte} :", { sorte: props.sorte })}</p>
        <ul class="muted small">
          <For each={vue().restes}>{(r) => <li>{r}</li>}</For>
        </ul>
      </Show>
      <Show when={vue().forcer}>
        <p class="muted small">{tr("Arrêter quand même ne perd rien : ce qui n'est pas parti reviendra quand ce {sorte} sera rallumé.", { sorte: props.sorte })}</p>
      </Show>
      <div class="machines-arret-actions">
        <Show when={vue().bloque}>
          <button class="petit" disabled={props.occupe} onClick={() => props.insister(false)}>{tr("Réessayer")}</button>
        </Show>
        <Show when={vue().forcer}>
          <button class="petit" disabled={props.occupe} onClick={() => props.insister(true)}>{tr("Arrêter quand même")}</button>
        </Show>
        <button class="petit discret" title={tr("Garder {nom} au travail", { nom: props.nom })} disabled={props.occupe} onClick={() => props.renoncer()}>
          {vue().pret ? tr("Le remettre au travail") : tr("Renoncer")}
        </button>
      </div>
    </div>
  );
}
