import { For, type JSX, Show, createResource } from "solid-js";

import { api } from "../api";
import { errorText } from "../dossiers";
import { direMesure, GENRES, barres, chiffres, parGenre, plusLong } from "../qualite";
import { ilYA } from "../quand";
import type { ProjectSync } from "../sync";
import ActionsCarte from "./ActionsCarte";
import { tr } from "../langues/langue";

/** La carte Qualité (docs/qualite.md) : ce que valent les tests du projet. */
export default function QualiteVue(props: {
  sync: ProjectSync;
  /** Comme pour les autres cartes : voir CarteVue. */
  entete: (actions: JSX.Element) => JSX.Element;
  onSupprimer?: () => void;
  repliees?: boolean;
  agrandie?: boolean;
  onAgrandir?: () => void;
  onPleinEcran?: () => void;
}) {
  const projet = props.sync.projectId;
  // Chaque passage des tests et chaque bug noté sont annoncés avec les versions.
  const [qualite] = createResource(
    () => [props.sync.montrees(), props.sync.status()] as const,
    () => api.apercus.qualite(projet),
  );
  const lue = () => (qualite.error ? undefined : qualite.latest);
  const creux = () => props.sync.montrees()[0]?.creux ?? [];
  const vide = () => !!lue() && !lue()!.mesures.length && !lue()!.bugs.length;

  return (
    <>
      {props.entete(
        <ActionsCarte
          agrandie={props.agrandie}
          onAgrandir={props.onAgrandir}
          onPleinEcran={props.onPleinEcran}
          onSupprimer={props.onSupprimer}
          repliees={props.repliees}
        />,
      )}
      <div class="carte-corps qualite">
        <Show when={qualite.error}>
          <p class="carte-erreurs small" role="alert">{errorText(qualite.error)}</p>
        </Show>
        <Show when={vide()}>
          <div class="carte-figee">
            <p>{tr("Rien à mesurer pour l'instant.")}</p>
            <p class="muted small">{tr("Quand un agent te montre une version, Binome lance tous les tests du projet (la recette « tester ») et range ici leur résultat. Les bugs que tu signales dans la carte Aperçu s'y ajoutent.")}</p>
          </div>
        </Show>
        <Show when={!vide() && lue()}>
          {(q) => (
            <>
              <dl class="qualite-chiffres">
                <For each={chiffres(q())}>
                  {(c) => (
                    <div>
                      <dt class="small">{c.nom}</dt>
                      <dd>
                        <strong>{c.valeur}</strong>
                        <span class="muted small">{c.detail}</span>
                      </dd>
                    </div>
                  )}
                </For>
              </dl>
              <Show when={q().mesures.length}>
                <section aria-labelledby="qualite-duree">
                  <h3 id="qualite-duree" class="small">{tr("Durée de chaque passage")}</h3>
                  <ol class="qualite-barres" role="list">
                    <For each={barres(q())}>
                      {(b) => (
                        <li
                          title={`${direMesure(b.mesure)}, ${ilYA(b.mesure.quand, Date.now())}`}
                          classList={{ echec: b.mesure.etat === "echoues" }}
                        >
                          <Show when={b.mesure.instable}>
                            <span class="qualite-instable" aria-hidden="true">≠</span>
                          </Show>
                          <span class="qualite-barre" role="img" aria-label={direMesure(b.mesure)} style={{ height: `${b.hauteur}%` }} />
                        </li>
                      )}
                    </For>
                  </ol>
                  <p class="muted small qualite-legende">
                    <span class="qualite-cle" aria-hidden="true" /> {tr("réussis||passages des tests")}
                    <span class="qualite-cle echec" aria-hidden="true" /> {tr("échoués||passages des tests")}
                    <span aria-hidden="true">≠</span> {tr("autre résultat sur le même code")}
                    <span>{tr("La plus haute barre : {duree}.", { duree: plusLong(q()) })}</span>
                  </p>
                </section>
              </Show>
              <Show when={creux().length}>
                <section>
                  <h3 class="small">{tr("Ces tests semblent ne rien vérifier")}</h3>
                  <ul class="qualite-liste small" role="list">
                    <For each={creux()}>{(c) => <li class="mono">{c}</li>}</For>
                  </ul>
                </section>
              </Show>
              <Show when={q().bugs.length}>
                <section>
                  <h3 class="small">{tr("Bugs que les tests ont laissé passer")}</h3>
                  <p class="muted small">
                    {tr("Il manquait : {genres}.", { genres: parGenre(q()).map((g) => `${GENRES[g.genre]} (${g.nombre})`).join(", ") })}
                  </p>
                  <ul class="qualite-liste small" role="list">
                    <For each={[...q().bugs].reverse()}>
                      {(b) => (
                        <li>
                          <span>{b.resume || tr("Sans description")}</span>
                          <span class="muted">
                            {ilYA(b.quand, Date.now())}, {b.test ? tr("attrapé par {test}", { test: b.test }) : tr("pas encore de test")}
                          </span>
                        </li>
                      )}
                    </For>
                  </ul>
                </section>
              </Show>
            </>
          )}
        </Show>
      </div>
    </>
  );
}
