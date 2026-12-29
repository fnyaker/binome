import { For, Index, Show, createMemo, createSignal, onCleanup } from "solid-js";

import {
  type EnActivite,
  type Outil,
  duree,
  enCeMoment,
  etatOutil,
  etapes,
  faitMaintenant,
  finDePensee,
  outilEnCours,
  planDe,
  sorteDeLigne,
} from "../activite";
import { actorColor } from "../api";
import { decouperTitre, nomDe } from "../code";
import { RepriseAgent } from "./RepriseAgent";
import { type ChatMessage, type ChatState, FIL, type Mentionable } from "../chat";
import { tr, trn } from "../langues/langue";

/** L'heure, à la seconde, tant que le composant est affiché. */
function horloge() {
  const [t, setT] = createSignal(Date.now());
  const timer = window.setInterval(() => setT(Date.now()), 1000);
  onCleanup(() => window.clearInterval(timer));
  return t;
}

function Depuis(props: { at: string }) {
  const t = horloge();
  return <span class="depuis mono">{duree(t() - Date.parse(props.at))}</span>;
}

/** Ce que fait chaque agent dans le fil affiché : une ligne par agent au
 * travail, les autres en pastilles, avec les fils où ils travaillent. */
export function EnCeMoment(props: {
  projectId: string;
  agents: Mentionable[];
  chat: ChatState;
  canal: string;
  onCanal: (id: string) => void;
}) {
  const lignes = createMemo(() => enCeMoment(props.agents, props.chat, props.canal));
  return (
    <div class="en-ce-moment" role="group" aria-label={tr("Agents")}>
      <Index each={lignes()} fallback={<span class="muted small">{tr("Aucun agent")}</span>}>
        {(l) => <Agent l={l()} projectId={props.projectId} chat={props.chat} canal={props.canal} onCanal={props.onCanal} />}
      </Index>
    </div>
  );
}

function Agent(props: { l: EnActivite; projectId: string; chat: ChatState; canal: string; onCanal: (id: string) => void }) {
  const l = () => props.l;
  return (
    <div class="agent-pill" classList={{ actif: l().actif }} data-agent-id={l().id} data-state={l().etat} data-pause={l().pause}>
      <span class="dot" aria-hidden="true" style={{ background: actorColor(l().id) }} />
      <span class="pill-name">{l().nom}</span>
      <Show when={l().actif || !l().pause}>
        <span class="pill-quoi" title={l().quoi}>{l().quoi}</span>
      </Show>
      <Show when={l().depuis}>{(at) => <Depuis at={at()} />}</Show>
      <Show when={l().plan}>{(p) => <span class="pill-suite">{p()}</span>}</Show>
      <Show when={l().ailleurs[0]}>
        {(f) => (
          <button class="link small pill-suite" onClick={() => props.onCanal(f().id)}>
            {f().id === FIL ? tr("Travaille dans le fil principal") : tr("Travaille dans « {nom} »", { nom: f().nom })}
            {l().ailleurs.length > 1 ? ` ${trn(l().ailleurs.length - 1, "et {n} autre", "et {n} autres")}` : ""}
          </button>
        )}
      </Show>
      <Show when={l().attente > 0}>
        <span class="pill-suite">
          {l().pause
            ? trn(l().attente, "Lira ton message quand tu le feras reprendre", "Lira tes {n} messages quand tu le feras reprendre")
            : trn(l().attente, "Lira ton message à la fin de ce tour", "Lira tes {n} messages à la fin de ce tour")}
        </span>
      </Show>
      <RepriseAgent projectId={props.projectId} agentId={l().id} fil={props.canal} nom={l().nom} chat={props.chat} />
    </div>
  );
}

/** Sous le message qui s'écrit : l'étape en cours et la fin de la réflexion.
 * Un outil en cours est déjà nommé juste au-dessus : on ne le répète pas. */
export function EnTrain(props: { m: ChatMessage; attend: boolean }) {
  // Le même choix que `faitMaintenant` : rien en cours, et rien d'écrit en dernier.
  const reflechit = () => !props.attend && !outilEnCours(props.m) && etapes(props.m).at(-1)?.t !== "texte";
  const quoi = () =>
    props.attend ? tr("Attend ton accord") : outilEnCours(props.m) ? tr("Au travail") : faitMaintenant(props.m);
  return (
    <div class="en-train">
      <Show when={reflechit() && finDePensee(props.m.thought)}>
        {(p) => <p class="pensee">{p()}</p>}
      </Show>
      <span class="en-train-quoi">
        <span class="battement" aria-hidden="true" />
        <span role="status">{quoi()}</span>
        <Depuis at={props.m.at} />
      </span>
    </div>
  );
}

export function Reflexion(props: { m: ChatMessage }) {
  return (
    <Show when={props.m.thought}>
      <details class="thought">
        <summary>{tr("Réflexion")}</summary>
        <div class="thought-text">{props.m.thought}</div>
      </details>
    </Show>
  );
}

const MARQUES = { pending: tr("à faire"), in_progress: tr("en cours"), completed: tr("fait") };

export function Plan(props: { m: ChatMessage }) {
  const plan = () => planDe(props.m);
  return (
    <Show when={plan().length > 0}>
      <ul class="activity plan" aria-label={tr("Plan")}>
        <Index each={plan()}>
          {(e) => (
            <li data-status={e().status}>
              <span class="marque" role="img" aria-label={MARQUES[e().status]} /> {e().content}
            </li>
          )}
        </Index>
      </ul>
    </Show>
  );
}

/** Outils montrés d'emblée ; les précédents se déplient. */
const VISIBLES = 3;

/** Les outils utilisés à un endroit du message. */
export function Outils(props: {
  outils: Outil[];
  fini: boolean;
  /** Ouvre dans la carte Code un fichier que l'outil a cité. */
  onOuvrir: (chemin: string) => void;
}) {
  const avant = () => props.outils.slice(0, -VISIBLES);
  return (
    <div class="outils">
      <Show when={avant().length > 0}>
        <details class="outils-avant">
          <summary>{trn(avant().length, "{n} action avant", "{n} actions avant")}</summary>
          <Index each={avant()}>{(o) => <UnOutil o={o()} fini={props.fini} onOuvrir={props.onOuvrir} />}</Index>
        </details>
      </Show>
      <Index each={props.outils.slice(-VISIBLES)}>{(o) => <UnOutil o={o()} fini={props.fini} onOuvrir={props.onOuvrir} />}</Index>
    </div>
  );
}

/** Fichiers montrés à la suite du titre ; au-delà, on dit combien. */
const AUTRES = 3;

function UnOutil(props: { o: Outil; fini: boolean; onOuvrir: (chemin: string) => void }) {
  const titre = createMemo(() => decouperTitre(props.o.title, props.o.files));
  // Dans un titre qui se déplie, le lien n'ouvre que le fichier.
  const Fichier = (p: { chemin: string; texte: string }) => (
    <button
      class="lien-fichier"
      title={tr("Ouvrir {chemin} dans la carte Code", { chemin: p.chemin })}
      onClick={(e) => {
        e.preventDefault();
        props.onOuvrir(p.chemin);
      }}
    >
      {p.texte}
    </button>
  );
  const etat = () => etatOutil(props.o, props.fini);
  const Titre = () => (
    <>
      <span class="activity-title">
        <For each={titre().morceaux}>
          {(m) => (m.fichier ? <Fichier chemin={m.fichier} texte={m.texte} /> : <>{m.texte}</>)}
        </For>
        <For each={titre().autres.slice(0, AUTRES)}>
          {(f, i) => (
            <>
              {i() ? ", " : " · "}
              <Fichier chemin={f} texte={nomDe(f)} />
            </>
          )}
        </For>
        <Show when={titre().autres.length > AUTRES}>{" "}{trn(titre().autres.length - AUTRES, "et {n} de plus", "et {n} de plus")}</Show>
      </span>
      <Show when={etat()}>{(e) => <span class="activity-etat">{e()}</span>}</Show>
    </>
  );
  return (
    <Show
      when={props.o.detail}
      fallback={
        <div class="activity tool" data-status={props.o.status}>
          <Titre />
        </div>
      }
    >
      {(detail) => (
        <details class="activity tool" data-status={props.o.status}>
          <summary>
            <Titre />
          </summary>
          <pre>
            <For each={detail().split("\n")}>
              {(ligne) => <span class={sorteDeLigne(props.o, ligne) ?? undefined}>{ligne + "\n"}</span>}
            </For>
          </pre>
        </details>
      )}
    </Show>
  );
}
