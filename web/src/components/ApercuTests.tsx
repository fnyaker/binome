import { For, Show, createEffect, createMemo, createSignal, on, onCleanup } from "solid-js";
import { Portal } from "solid-js/web";

import { api } from "../api";
import { errorText } from "../dossiers";
import { type VersionMontree, avant, boutonTests, aEprouver, direAvis, direDetection, direReculs, direTests, motTests, prete, reculsAVoir } from "../montrees";
import { ilYA } from "../quand";
import Modal from "./Modal";
import { fragments, tr } from "../langues/langue";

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
          aria-label={tr("Tests complets")}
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
              <Show when={aEprouver(props.version)}>
                <button
                  class="small ghost"
                  title={tr("Glisse de petits défauts dans une copie du code changé et relance les tests à chaque fois. Sans conteneur, ce code abîmé tourne sur ton PC.")}
                  onClick={() => void agir(() => api.apercus.eprouver(props.projet, props.version.id))}
                >{tr("Éprouver les tests")}</button>
              </Show>
              <Show when={etat() === "en-cours" || props.version.detection?.etat === "en-cours"}>
                <button class="small ghost" onClick={() => void agir(() => api.apercus.arreter(props.projet))}>{tr("Arrêter les tests")}</button>
              </Show>
            </Show>
            <Show when={["en-cours", "echoues", "reussis"].includes(etat())}>
              <button
                class="small ghost"
                aria-expanded={journal() !== null ? "true" : "false"}
                onClick={() => (journal() === null ? void lire() : setJournal(null))}
              >{tr("Journal des tests")}</button>
            </Show>
          </div>
          <Show when={props.version.tests.instables}>
            <p class="small">{tr("Ces tests ont donné un autre résultat sur le même code : l'un d'eux est instable. {nom} doit le réparer.", { nom: props.version.nom })}</p>
          </Show>
          <Show when={etat() === "accord"}>
            <pre class="mono small">{props.version.tests.commande}</pre>
          </Show>
          <Show when={etat() === "echoues" && journal() === null && props.version.tests.resume}>
            <pre class="mono small">{props.version.tests.resume}</pre>
          </Show>
          <Show when={journal() !== null}>
            <pre class="mono small" aria-label={tr("Journal des tests")}>{journal() || tr("Rien d'écrit pour l'instant.")}</pre>
          </Show>
          <Show when={props.version.detection}>
            {(d) => (
              <div class="apercu-reculs" role="group" aria-label={tr("Tests mis à l'épreuve")}>
                <p class="small">{direDetection(d())}</p>
                <Show when={d().survivants.length}>
                  <ul class="small" role="list">
                    <For each={d().survivants}>
                      {(x) => (
                        <li>
                          <span class="muted">{tr("{fichier}, ligne {ligne} : aucun test ne voit que", { fichier: x.fichier, ligne: x.ligne })}</span>
                          <code class="mono">{x.avant}</code>
                          <span class="muted">{tr("est devenu")}</span>
                          <code class="mono">{x.apres}</code>
                        </li>
                      )}
                    </For>
                  </ul>
                </Show>
              </div>
            )}
          </Show>
          <Show when={reculsAVoir(props.version)}>
            <div class="apercu-reculs" role="group" aria-label={tr("Tests retirés ou changés")}>
              <div class="apercu-avis-ligne">
                <p class="small">
                  <For each={fragments(tr("<fort>Des tests ont été retirés ou changés</fort> depuis la dernière version que tu as trouvée bonne."))}>
                    {(f) => (f.balise ? <strong>{f.texte}</strong> : f.texte)}
                  </For>
                </p>
                <Show when={!props.lectureSeule}>
                  <button class="small" onClick={() => void agir(() => api.apercus.accepter(props.projet, props.version.id))}>{tr("C'est voulu")}</button>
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
      <ul class="apercu-recettes apercu-versions" role="list" aria-label={tr("Versions montrées")}>
        <For
          each={props.versions}
          fallback={
            <li class="muted small">{tr("Chaque version qu'un agent te montre se range ici, avec son image, ton avis et le résultat de ses tests.")}</li>
          }
        >
          {(v) => (
            <li>
              <Show when={v.image} fallback={<span class="apercu-vignette" aria-hidden="true" />}>
                <button class="apercu-vignette" title={tr("Agrandir et comparer")} aria-label={tr("Voir la version de {nom}, {quand}", { nom: v.nom, quand: ilYA(v.quand, Date.now()) })} onClick={() => setComparee(v.id)}>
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
                  <span class="small">{tr("Toi : {texte}", { texte: v.avis!.texte })}</span>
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
            <Modal title={tr("Version montrée")} wide onClose={() => setComparee(null)}>
              <div class="apercu-comparaison">
                <Show when={avant(props.versions, v())}>
                  {(a) => (
                    <figure>
                      <figcaption class="small">{tr("Avant ({avis}, {quand})", { avis: direAvis(a()).toLowerCase(), quand: ilYA(a().quand, Date.now()) })}</figcaption>
                      <img src={image(a())} alt={tr("L'application avant")} />
                    </figure>
                  )}
                </Show>
                <figure>
                  <figcaption class="small">
                    {avant(props.versions, v()) ? tr("Après") : tr("Première image")} ({direAvis(v()).toLowerCase()}, {ilYA(v().quand, Date.now())})
                  </figcaption>
                  <img src={image(v())} alt={tr("L'application dans cette version")} />
                </figure>
              </div>
            </Modal>
          </Portal>
        )}
      </Show>
    </>
  );
}
