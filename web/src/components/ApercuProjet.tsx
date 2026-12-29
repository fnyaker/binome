// Le canevas qu'un modèle de projet et ses cases donneraient, dessiné aux vraies
// places (docs/modeles-de-projet.md § 5).

import { For, Show, createResource } from "solid-js";

import { api } from "../api";
import { errorText } from "../dossiers";
import { type Apports, type Plan, direAbsents, feuilles, iconeBoite, placer, resumer } from "../projets";
import { projetsApi } from "../projetsApi";
import Icone from "./Icone";
import { tr } from "../langues/langue";

const GENRES = { note: "note", carte: "carte", canevas: "sous-canevas", cadre: "cadre" };

function Dessin(props: { nom: string; plan: Plan }) {
  const dit = () => props.plan.boites.map((b) => `${GENRES[b.genre]} ${b.titre || tr("sans titre")}`).join(", ");
  const ratio = () => props.plan.largeur / props.plan.hauteur;
  return (
    <figure class="plan">
      <figcaption>{props.nom}</figcaption>
      <div class="plan-fond">
        <div class="plan-feuille" role="img" aria-label={`${props.nom} : ${dit()}`} style={{ "--ratio": ratio() }}>
          <For each={props.plan.boites}>
            {(b) => (
              <div class="plan-boite" data-genre={b.genre} style={placer(b, props.plan)}>
                <span class="plan-titre">
                  <Icone nom={iconeBoite(b)} taille={13} />
                  <span>{b.titre}</span>
                </span>
                <Show when={b.plan}>
                  {(p) => (
                    <span class="plan-mini">
                      <For each={p().boites}>{(d) => <span data-genre={d.genre} style={placer(d, p())} />}</For>
                    </span>
                  )}
                </Show>
              </div>
            )}
          </For>
        </div>
      </div>
    </figure>
  );
}

export default function ApercuProjet(props: { modele: string; options: string[]; apports: Apports }) {
  // Une réponse que d'autres cases ont dépassée est ignorée (createResource).
  const [lecture, { refetch }] = createResource(
    () => ({ modele: props.modele, options: props.options }),
    (q) => projetsApi.apercu(q.modele, q.options),
  );
  const [reglages] = createResource(() => api.settings().catch(() => null));
  /** Un projet neuf n'a pas d'agent : sans harness par défaut, ceux du modèle ne tournent nulle part. */
  const absents = () => (reglages() && !reglages()!.defaultHarness ? direAbsents(props.apports.agents) : "");
  const plan = () => (lecture.error ? undefined : lecture.latest);
  return (
    <section class="projet-apercu" aria-label={tr("Aperçu du canevas")} aria-busy={lecture.loading}>
      <header>
        <h3 class="etiquette">{tr("Aperçu")}</h3>
        <p role="status">{plan() ? resumer(plan()!, props.apports) : ""}</p>
      </header>
      <Show when={absents()}>
        <p class="hint" role="note">
          {absents()}
        </p>
      </Show>
      <Show
        when={!lecture.error}
        fallback={
          <div class="erreur" role="alert">
            <strong>{tr("L'aperçu ne se dessine pas")}</strong>
            <p>{errorText(lecture.error)}</p>
            <button type="button" onClick={() => void refetch()}>{tr("Réessayer")}</button>
          </div>
        }
      >
        <Show when={plan()} fallback={<p class="projet-attente">{tr("Dessin de l'aperçu…")}</p>}>
          {(p) => (
            <div class="plans">
              <For each={feuilles(p())}>{(f) => <Dessin nom={f.nom} plan={f.plan} />}</For>
            </div>
          )}
        </Show>
      </Show>
    </section>
  );
}
