// La carte Flux (docs/flux.md § 2) : les flux du projet, ceux qui tournent,
// l'historique ; un flux s'ouvre dans la carte même, pour le dessiner ou le
// suivre.

import { For, Match, Show, Switch, createEffect, createMemo, createResource, createSignal } from "solid-js";

import { api } from "../../api";
import { creerFlux, reglerFlux } from "../../flux/ecrire";
import { type Fiche, type Flux, confier, declencheursDe, direDeclencheur, entreeDe, estCarteFlux, fluxDe, fluxNeuf, listerFlux, nomLibre, sansAgent } from "../../flux/modele";
import { type Recit, dernieres, direOrigine, enCours, questions } from "../../flux/recits";
import { prendreFlux } from "../../flux/voulu";
import { aToi, parNiveau } from "../../modeles";
import type { AgentNomme } from "../../notifier";
import { ilYA } from "../../quand";
import ActionsCarte from "../ActionsCarte";
import Icone from "../Icone";
import OuvrirPartage from "../OuvrirPartage";
import EditeurFlux from "./EditeurFlux";
import Lancement from "./Lancement";
import QuestionFlux, { CarteQuestion, type PropsNative } from "./Question";
import SuiviFlux, { EtatRecit, creerHeure, dureeDe } from "./SuiviFlux";
import { titreElement } from "./reglages";
import "../../flux.css";
import { tr } from "../../langues/langue";

type Vue = { genre: "liste" } | { genre: "flux"; id: string } | { genre: "suivi"; execution: string };
type Onglet = "flux" | "cours" | "historique";

/** Les cartes que l'interface dessine pour les flux. */
export default function CarteDesFlux(props: PropsNative & { agents: AgentNomme[] }) {
  return (
    <Show when={estCarteFlux(props.sync.state.elements[props.id] ?? {})} fallback={<CarteQuestion {...props} />}>
      <FluxVue {...props} />
    </Show>
  );
}

function FluxVue(props: PropsNative & { agents: AgentNomme[] }) {
  const { sync } = props;
  const [vue, setVue] = createSignal<Vue>({ genre: "liste" });
  const [onglet, setOnglet] = createSignal<Onglet>("flux");
  const [neuf, setNeuf] = createSignal(false);
  const [aLancer, setALancer] = createSignal<string | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);

  const fiches = createMemo(() => listerFlux(sync.state));
  const ids = createMemo(() => fiches().map((f) => f.id), [], { equals: (a, b) => a.join() === b.join() });
  const recits = () => sync.flux().filter((r) => r.origine.genre !== "essai");
  const tournent = () => recits().filter(enCours);
  const derniere = createMemo(() => dernieres(recits()));
  const heure = creerHeure(() => true);
  const ouvert = () => {
    const v = vue();
    return v.genre === "flux" ? fluxDe(sync.state, v.id) : null;
  };
  // Supprimé, ou annulé : on revient à la liste.
  createEffect(() => vue().genre === "flux" && sync.ready() && !ouvert() && setVue({ genre: "liste" }));

  const suivre = (execution: string) => {
    setALancer(null);
    setVue({ genre: "suivi", execution });
  };
  const ouvrir = (id: string) => setVue({ genre: "flux", id });
  // Demandé d'ailleurs : « Relire », dans la conversation.
  createEffect(() => {
    const id = prendreFlux();
    if (id) ouvrir(id);
  });
  const agir = async (f: () => Promise<unknown>) => {
    setErreur(null);
    try {
      await f();
    } catch (e) {
      setErreur((e as Error).message);
    }
  };
  const lancer = (f: Fiche) => {
    if (entreeDe(f).length > 0) return setALancer(aLancer() === f.id ? null : f.id);
    void agir(async () => suivre((await api.flux.lancer(sync.projectId, f.id, {})).execution));
  };

  // ---- Un flux neuf -----------------------------------------------------------

  const [modeles, { refetch }] = createResource(
    () => neuf() || (sync.ready() && ids().length === 0),
    () => api.flux.modeles(sync.projectId).catch(() => []),
  );
  const [partage, setPartage] = createSignal(false);
  const creer = (f: Flux) => {
    let id = "";
    const nom = nomLibre(f.nom, fiches().map((x) => x.nom));
    sync.edit((d) => (id = creerFlux(d, { ...confier(f, props.agents.map((a) => a.name)), nom })), tr("nouveau flux {nom}", { nom }));
    if (!id) return;
    setNeuf(false);
    ouvrir(id);
  };
  const Choix = () => (
    <div class="flux-neufs">
      <button class="flux-modele" onClick={() => creer(fluxNeuf(tr("Nouveau flux"), props.agents[0]?.name))}>
        <strong>{tr("Partir de zéro")}</strong>
        <span class="muted small">{tr("Un départ, une étape, et tu dessines la suite.")}</span>
      </button>
      <For each={parNiveau(modeles.latest ?? [])}>
        {(g) => (
          <>
            <span class="etiquette">{g.titre}</span>
            <For each={g.modeles}>
              {(m) => (
                <div class="flux-modele-garde">
                  <button class="flux-modele" onClick={() => creer(m.flux)}>
                    <strong>{m.flux.nom}</strong>
                    <span class="muted small">{m.flux.description || tr("Version {version}", { version: m.version })}</span>
                  </button>
                  <Show when={aToi(m)}>
                    <button
                      class="icon"
                      aria-label={tr("Ne plus garder {nom}", { nom: m.flux.nom })}
                      title={tr("Ne plus garder ce modèle")}
                      onClick={() => agir(async () => (await api.modeles.effacer(sync.projectId, m), await refetch()))}
                    >
                      <Icone nom="fermer" taille={14} />
                    </button>
                  </Show>
                </div>
              )}
            </For>
          </>
        )}
      </For>
      <button class="flux-modele" onClick={() => setPartage(true)}>
        <strong>{tr("Ouvrir un fichier partagé…")}</strong>
        <span class="muted small">{tr("Un flux qu'on t'a donné.")}</span>
      </button>
    </div>
  );

  // ---- L'historique -------------------------------------------------------------

  const [histoire] = createResource(
    // Relu quand une exécution finit, pas à chaque étape.
    () => onglet() === "historique" && vue().genre === "liste" && `h${recits().filter((r) => !enCours(r)).length}${recits()[0]?.id}`,
    () => api.flux.executions(sync.projectId).catch((e: Error) => (setErreur(e.message), [] as Recit[])),
  );
  const passees = () => (histoire.latest ?? []).filter((r) => !enCours(r) && r.origine.genre !== "essai");

  const Lignes = (p: { liste: Recit[]; vide: string; arreter?: boolean }) => (
    <ul class="flux-lignes" role="list">
      <For each={p.liste.map((r) => r.id)} fallback={<li class="vide">{p.vide}</li>}>
        {(id) => {
          const r = createMemo<Recit>((avant) => p.liste.find((x) => x.id === id) ?? avant!);
          return (
            <li class="flux-execution">
              <button class="flux-ligne-ouvrir" onClick={() => suivre(id)}>
                <strong>{r().nom}</strong>
                <span class="muted small">
                  {direOrigine(r().origine, r().nom)}, {ilYA(r().debut, heure())}
                </span>
              </button>
              <span class="muted small mono">{dureeDe(r(), heure())}</span>
              <EtatRecit recit={r()} />
              <Show when={p.arreter}>
                <button class="petit" aria-label={tr("Arrêter {nom}", { nom: r().nom })} onClick={() => agir(() => api.flux.arreter(sync.projectId, id))}>{tr("Arrêter")}</button>
              </Show>
            </li>
          );
        }}
      </For>
    </ul>
  );

  const Ligne = (p: { id: string }) => {
    const f = createMemo<Fiche>((avant) => fluxDe(sync.state, p.id) ?? avant!);
    const der = () => derniere()[p.id];
    const lance = () => declencheursDe(f()).map((d) => direDeclencheur(d, f().nom, (e) => titreElement(sync.state, e)));
    return (
      <li class="flux-fiche" classList={{ eteint: !f().actif }} data-flux={p.id}>
        <div class="flux-fiche-tete">
          <button class="flux-ligne-ouvrir" onClick={() => ouvrir(p.id)}>
            <strong>{f().nom}</strong>
            <Show when={f().description}>
              <span class="muted small">{f().description}</span>
            </Show>
          </button>
          <Show when={!f().aValider} fallback={
            <button class="petit primary" onClick={() => ouvrir(p.id)}>{tr("Relire||vérifier")}</button>
          }>
            <button class="petit" aria-expanded={entreeDe(f()).length > 0 ? aLancer() === p.id : undefined} aria-label={tr("Lancer {nom}", { nom: f().nom })} onClick={() => lancer(f())}>
              <Icone nom="lecture" taille={16} />
              {tr("Lancer")}
            </button>
          </Show>
        </div>
        <div class="flux-fiche-pied">
          <Show when={f().aValider}>
            <span class="carte-marque attention">{tr("À valider")}</span>
          </Show>
          <Show when={sansAgent(f(), props.agents.map((a) => a.name)).length > 0}>
            <button class="carte-marque danger" onClick={() => ouvrir(p.id)}>{tr("Étapes sans agent")}</button>
          </Show>
          <Show when={f().auteurNom}>
            <span class="muted small">{tr("Écrit par {auteurNom}", { auteurNom: f().auteurNom })}</span>
          </Show>
          <Show when={lance().length > 0}>
            <label class="flux-case small" title={tr("Éteint, il ne part plus tout seul ; « Lancer » marche toujours")}>
              <input
                type="checkbox"
                aria-label={tr("{nom} part tout seul", { nom: f().nom })}
                checked={f().actif}
                onChange={(e) => {
                  const v = e.currentTarget.checked;
                  sync.edit((d) => reglerFlux(d, p.id, "actif", v), v ? tr("flux {nom} allumé", { nom: f().nom }) : tr("flux {nom} éteint", { nom: f().nom }));
                }}
              />
              <span class="muted">{lance().join(", ")}</span>
            </label>
          </Show>
          <Show when={der()}>
            {(r) => (
              <button class="flux-derniere" aria-label={tr("Dernière exécution de {nom}", { nom: f().nom })} onClick={() => suivre(r().id)}>
                <EtatRecit recit={r()} />
                <span class="muted small">{enCours(r()) ? dureeDe(r(), heure()) : ilYA(r().debut, heure())}</span>
              </button>
            )}
          </Show>
        </div>
        <Show when={aLancer() === p.id}>
          <Lancement projet={sync.projectId} flux={f()} onLance={suivre} />
        </Show>
      </li>
    );
  };

  const ONGLETS = (): { id: Onglet; nom: string }[] => [
    { id: "flux", nom: tr("Flux") },
    { id: "cours", nom: tournent().length > 0 ? tr("En cours ({length})", { length: tournent().length }) : tr("En cours") },
    { id: "historique", nom: tr("Historique") },
  ];
  /** Dans la carte, ces touches sont à elle : elles ne touchent pas au canevas. */
  const surTouche = (e: KeyboardEvent) => {
    if (["Delete", "Backspace", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(e.key)) e.stopPropagation();
  };
  const garder = (e: Event) => e.stopPropagation();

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
      <div class="carte-corps flux" onKeyDown={surTouche} on:copy={garder} on:cut={garder} on:paste={garder} on:wheel={garder}>
        <Switch
          fallback={
            <>
              <div class="flux-barre">
                <div class="onglets" role="tablist" aria-label={tr("Flux de travail")}>
                  <For each={["flux", "cours", "historique"] as Onglet[]}>
                    {(o) => (
                      <button role="tab" class="petit" aria-selected={onglet() === o ? "true" : "false"} onClick={() => setOnglet(o)}>
                        {ONGLETS().find((x) => x.id === o)!.nom}
                      </button>
                    )}
                  </For>
                </div>
                <Show when={onglet() === "flux" && ids().length > 0}>
                  <span class="flux-barre-fin">
                    <button class="petit" aria-expanded={neuf() ? "true" : "false"} onClick={() => setNeuf(!neuf())}>
                      <Icone nom="plus" taille={16} />
                      {tr("Nouveau flux")}
                    </button>
                  </span>
                </Show>
              </div>
              <Show when={erreur()}>
                <p class="carte-erreurs small" role="alert">
                  {erreur()}
                </p>
              </Show>
              <div class="flux-defile">
                <For each={questions(sync.flux())}>{(q) => <QuestionFlux sync={sync} question={q} repliee />}</For>
                <Switch>
                  <Match when={onglet() === "flux"}>
                    <Show when={ids().length === 0}>
                      <div class="flux-accueil">
                        <h3>{tr("Aucun flux pour l'instant")}</h3>
                        <p class="muted">
                          {props.agents[0]
                            ? tr("Un flux enchaîne des étapes : un agent écrit, un autre relit, un script vérifie, tu tranches. Pars d'un modèle, ou demande-en un à {agent}.", {
                                agent: props.agents[0].name,
                              })
                            : tr("Un flux enchaîne des étapes : un agent écrit, un autre relit, un script vérifie, tu tranches. Pars d'un modèle, ou demande-en un à un agent.")}
                        </p>
                      </div>
                    </Show>
                    <Show when={neuf() || ids().length === 0}>
                      <Choix />
                    </Show>
                    <ul class="flux-lignes" role="list">
                      <For each={ids()}>{(id) => <Ligne id={id} />}</For>
                    </ul>
                  </Match>
                  <Match when={onglet() === "cours"}>
                    <Lignes liste={tournent()} vide={tr("Rien ne tourne.")} arreter />
                  </Match>
                  <Match when={onglet() === "historique"}>
                    <Lignes liste={passees()} vide={histoire.loading ? tr("Lecture…") : tr("Aucun flux n'a encore tourné.")} />
                  </Match>
                </Switch>
              </div>
            </>
          }
        >
          <Match when={ouvert()?.id} keyed>
            {(id) => (
              <EditeurFlux
                sync={sync}
                flux={ouvert() ?? fluxDe(sync.state, id)!}
                agents={props.agents}
                onRetour={() => setVue({ genre: "liste" })}
                onSuivre={suivre}
                onOuvrir={ouvrir}
              />
            )}
          </Match>
          <Match when={vue().genre === "suivi" && (vue() as { execution: string }).execution}>
            {(e) => (
              <SuiviFlux sync={sync} execution={e()} onRetour={() => setVue({ genre: "liste" })} onModifier={ouvrir} onSuivre={suivre} />
            )}
          </Match>
        </Switch>
      </div>
      <Show when={partage()}>
        <OuvrirPartage projet={sync.projectId} onGarde={() => refetch()} onClose={() => setPartage(false)} />
      </Show>
    </>
  );
}
