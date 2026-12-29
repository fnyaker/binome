// Les versions d'un flux (docs/flux.md § 7) : qui a changé quoi, le flux tel
// qu'il était, ce qui a changé depuis, et y revenir.

import { For, Show, createEffect, createResource, createSignal, on, onCleanup } from "solid-js";

import { api, type VersionFlux, type VersionVue } from "../../api";
import type { Flux } from "../../flux/modele";
import { majuscule } from "../../heritage";
import { ilYA } from "../../quand";
import type { ProjectSync } from "../../sync";
import { TetePanneau } from "./PanneauEtape";
import { tr } from "../../langues/langue";

/** Le temps que la salle range ce qui vient de changer ; plus long sur un PC
 * chargé, d'où deux relectures de plus. */
const RANGER_MS = [500, 2000, 5000];

export default function VersionsFlux(props: {
  sync: ProjectSync;
  flux: string;
  /** Le contenu du flux : quand il change, la liste se relit. */
  contenu: string;
  /** Montre ce flux à la place de celui d'aujourd'hui ; `null` : revient à lui. */
  onVoir: (flux: Flux | null) => void;
  onFermer: () => void;
}) {
  const projet = props.sync.projectId;
  // Relue pareille, elle reste la même : ses lignes gardent le focus.
  const [liste, { refetch }] = createResource<VersionFlux[]>(async (_, { value }) => {
    const lue = await api.flux.versions(projet, props.flux).catch((e: Error) => (setErreur(e.message), []));
    return JSON.stringify(lue) === JSON.stringify(value) ? value! : lue;
  });
  const [vue, setVue] = createSignal<VersionVue | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const agir = async (f: () => Promise<unknown>) => {
    setErreur(null);
    try {
      await f();
    } catch (e) {
      setErreur((e as Error).message);
    }
  };
  const montrer = (v: VersionVue | null) => {
    setVue(v);
    props.onVoir(v?.flux ?? null);
  };
  const ouvrir = (n: number) =>
    vue()?.version.n === n ? montrer(null) : agir(async () => montrer(await api.flux.version(projet, props.flux, n)));
  createEffect(
    on(
      () => props.contenu,
      () => {
        // Au montage aussi : le flux a pu changer juste avant.
        const comparer = () => {
          const n = vue()?.version.n;
          if (n) void agir(async () => montrer(await api.flux.version(projet, props.flux, n)));
        };
        const attentes = RANGER_MS.map((ms) => setTimeout(() => (void refetch(), comparer()), ms));
        onCleanup(() => attentes.forEach(clearTimeout));
      },
    ),
  );
  onCleanup(() => props.onVoir(null));
  const revenir = (n: number) =>
    agir(async () => {
      await api.flux.revenir(projet, props.flux, n, props.sync.actor);
      montrer(null);
      await refetch();
    });

  return (
    <aside class="flux-panneau" aria-label={tr("Versions du flux")}>
      <TetePanneau titre={tr("Versions")} aide={vue() ? tr("Version {n}, comparée à maintenant", { n: vue()!.version.n }) : tr("Chaque modification est gardée.")} onFermer={props.onFermer} />
      <div class="flux-panneau-corps">
        <Show when={erreur()}>
          <p class="error small" role="alert">
            {erreur()}
          </p>
        </Show>
        <Show when={liste()?.length === 0}>
          <p class="muted small">{tr("Aucune version encore : la première viendra avec la prochaine modification.")}</p>
        </Show>
        <ul class="flux-lignes">
          <For each={liste()}>
            {(v, i) => {
              const ouverte = () => vue()?.version.n === v.n;
              return (
                <li class="flux-version" classList={{ ouverte: ouverte() }}>
                  <button class="flux-ligne-ouvrir" aria-expanded={ouverte()} onClick={() => ouvrir(v.n)}>
                    <strong>{majuscule(v.summary)}</strong>
                    <span class="muted small">
                      {[`${v.n}`, v.actorName, ilYA(v.at, Date.now()), i() === 0 && tr("la dernière"), v.aValider && tr("jamais validée")].filter(Boolean).join(" · ")}
                    </span>
                  </button>
                  <Show when={ouverte() && vue()}>
                    {(o) => (
                      <div class="flux-liste">
                        <Show when={o().ecarts.length > 0} fallback={<p class="muted small">{tr("Le flux est encore ainsi.")}</p>}>
                          <span class="etiquette">{tr("Changé depuis")}</span>
                          <ul class="flux-ecarts">
                            <For each={o().ecarts}>
                              {(e) => (
                                <li>
                                  <span class="small">{majuscule(e.quoi)}</span>
                                  <Show when={e.avant !== undefined}>
                                    <pre class="flux-valeur avant" aria-label={tr("Avant")}>{e.avant}</pre>
                                  </Show>
                                  <Show when={e.apres !== undefined}>
                                    <pre class="flux-valeur apres" aria-label={tr("Maintenant")}>{e.apres}</pre>
                                  </Show>
                                </li>
                              )}
                            </For>
                          </ul>
                          <Show when={!props.sync.readOnly()}>
                            <button class="petit primary" onClick={() => revenir(v.n)}>{tr("Revenir à cette version")}</button>
                          </Show>
                        </Show>
                      </div>
                    )}
                  </Show>
                </li>
              );
            }}
          </For>
        </ul>
      </div>
    </aside>
  );
}
