import { For, Show, createEffect, createMemo, createSignal, on, onCleanup } from "solid-js";
import { Portal } from "solid-js/web";

import { api } from "../api";
import { errorText } from "../dossiers";
import { type VersionMontree, avant, boutonTests, direAvis, direReculs, direTests, motTests, prete, reculsAVoir } from "../montrees";
import { ilYA } from "../quand";
import Modal from "./Modal";

/** Le journal ouvert se relit à ce rythme tant que les tests tournent. */
const RELECTURE_MS = 1500;

/** Les tests complets de la dernière version montrée (docs/apercu.md § 6) : où
 * ils en sont, et de quoi les lancer, les arrêter, lire leur journal. */
export default function ApercuTests(props: { projet: string; version: VersionMontree; lectureSeule: boolean }) {
  const [journal, setJournal] = createSignal<string | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const etat = () => props.version.tests.etat;
  const agir = async (f: () => Promise<unknown>) => {
    setErreur(null);
    try {
      await f();
    } catch (e) {
      setErreur(errorText(e));
    }
  };
  const lire = () => agir(async () => setJournal(await api.apercus.journal(props.projet, props.version.id)));
  createEffect(
    on([etat, () => journal() !== null], ([e, ouvert]) => {
      if (!ouvert) return;
      void lire();
      if (e !== "en-cours") return;
      const t = setInterval(() => void lire(), RELECTURE_MS);
      onCleanup(() => clearInterval(t));
    }),
  );
  createEffect(on(() => props.version.id, () => setJournal(null), { defer: true }));

  return (
    <Show when={direTests(props.version)}>
      {(texte) => (
        <section
          class="apercu-tests"
          classList={{ danger: etat() === "echoues", bon: prete(props.version) }}
          aria-label="Tests complets"
        >
          <div class="apercu-avis-ligne">
            <p class="small" role="status">
              {texte()}
            </p>
            <Show when={!props.lectureSeule}>
              <Show when={boutonTests(props.version)}>
                {(nom) => (
                  <button class="small" title={props.version.tests.commande} onClick={() => void agir(() => api.apercus.tester(props.projet, props.version.id))}>
                    {nom()}
                  </button>
                )}
              </Show>
              <Show when={etat() === "en-cours"}>
                <button class="small ghost" onClick={() => void agir(() => api.apercus.arreter(props.projet))}>
                  Arrêter les tests
                </button>
              </Show>
            </Show>
            <Show when={["en-cours", "echoues", "reussis"].includes(etat())}>
              <button
                class="small ghost"
                aria-expanded={journal() !== null ? "true" : "false"}
                onClick={() => (journal() === null ? void lire() : setJournal(null))}
              >
                Journal des tests
              </button>
            </Show>
          </div>
          <Show when={props.version.tests.instables}>
            <p class="small">Ces tests ont donné un autre résultat sur le même code : l'un d'eux est instable. {props.version.nom} doit le réparer.</p>
          </Show>
          <Show when={etat() === "accord"}>
            <pre class="mono small">{props.version.tests.commande}</pre>
          </Show>
          <Show when={etat() === "echoues" && journal() === null && props.version.tests.resume}>
            <pre class="mono small">{props.version.tests.resume}</pre>
          </Show>
          <Show when={journal() !== null}>
            <pre class="mono small" aria-label="Journal des tests">{journal() || "Rien d'écrit pour l'instant."}</pre>
          </Show>
          <Show when={reculsAVoir(props.version)}>
            <div class="apercu-reculs" role="group" aria-label="Tests retirés ou changés">
              <div class="apercu-avis-ligne">
                <p class="small">
                  <strong>Des tests ont été retirés ou changés</strong> depuis la dernière version que tu as trouvée bonne.
                </p>
                <Show when={!props.lectureSeule}>
                  <button class="small" onClick={() => void agir(() => api.apercus.accepter(props.projet, props.version.id))}>
                    C'est voulu
                  </button>
                </Show>
              </div>
              <ul class="small" role="list">
                <For each={direReculs(props.version)}>
                  {(r) => (
                    <li>
                      <span class="muted">{r.quoi}, {r.fichier}</span>
                      <code class="mono">{r.ligne}</code>
                    </li>
                  )}
                </For>
              </ul>
            </div>
          </Show>
          <Show when={erreur()}>
            <p class="error small" role="alert">{erreur()}</p>
          </Show>
        </section>
      )}
    </Show>
  );
}

/** L'historique des versions montrées, avec leur image et leur avis. */
export function VersionsMontrees(props: { projet: string; versions: VersionMontree[] }) {
  const [comparee, setComparee] = createSignal<string | null>(null);
  const version = createMemo(() => props.versions.find((v) => v.id === comparee()));
  const image = (v: VersionMontree) => api.apercus.image(props.projet, v.id);
  return (
    <>
      <ul class="apercu-recettes apercu-versions" role="list" aria-label="Versions montrées">
        <For
          each={props.versions}
          fallback={
            <li class="muted small">
              Chaque version qu'un agent te montre se range ici, avec son image, ton avis et le résultat de ses tests.
            </li>
          }
        >
          {(v) => (
            <li>
              <Show when={v.image} fallback={<span class="apercu-vignette" aria-hidden="true" />}>
                <button class="apercu-vignette" title="Agrandir et comparer" aria-label={`Voir la version de ${v.nom}, ${ilYA(v.quand, Date.now())}`} onClick={() => setComparee(v.id)}>
                  <img src={image(v)} alt="" loading="lazy" />
                </button>
              </Show>
              <div class="apercu-version">
                <span class="small">
                  <strong>{direAvis(v)}</strong>
                  <Show when={motTests(v)}>{(m) => <>, {m()}</>}</Show>
                </span>
                <span class="muted small">
                  {v.nom}, {ilYA(v.quand, Date.now())}
                </span>
                <Show when={v.question}>
                  <span class="small">{v.question}</span>
                </Show>
                <Show when={v.avis?.texte}>
                  <span class="small">Toi : {v.avis!.texte}</span>
                </Show>
              </div>
            </li>
          )}
        </For>
      </ul>
      <Show when={version()}>
        {(v) => (
          // Hors de la carte : le canevas la déplace et la rogne.
          <Portal>
            <Modal title="Version montrée" wide onClose={() => setComparee(null)}>
              <div class="apercu-comparaison">
                <Show when={avant(props.versions, v())}>
                  {(a) => (
                    <figure>
                      <figcaption class="small">Avant ({direAvis(a()).toLowerCase()}, {ilYA(a().quand, Date.now())})</figcaption>
                      <img src={image(a())} alt="L'application avant" />
                    </figure>
                  )}
                </Show>
                <figure>
                  <figcaption class="small">
                    {avant(props.versions, v()) ? "Après" : "Première image"} ({direAvis(v()).toLowerCase()}, {ilYA(v().quand, Date.now())})
                  </figcaption>
                  <img src={image(v())} alt="L'application dans cette version" />
                </figure>
              </div>
            </Modal>
          </Portal>
        )}
      </Show>
    </>
  );
}
