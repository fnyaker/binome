// L'éditeur d'un flux (docs/flux.md § 3) : le dessin, le panneau de l'étape
// choisie, le choix d'une étape neuve, et de quoi le lancer.

import { For, Match, Show, Switch, createEffect, createSignal, on, onCleanup } from "solid-js";

import { api } from "../../api";
import { partager } from "../../echange";
import {
  ajouterEtape,
  confierEtapes,
  creerFlux,
  delier,
  deplacerEtape,
  ranger,
  reglerFlux,
  relier,
  supprimerEtape,
  supprimerFlux,
} from "../../flux/ecrire";
import { FAMILLES, MORCEAUX, type Fiche, type Flux, type Probleme, SORTES, type Morceau, type Sorte, entreeDe, listerFlux, nomLibre, nu, paramsDuMorceau, paramsNeufs, sansAgent } from "../../flux/modele";
import { enCours } from "../../flux/recits";
import { libre, placeApres, placeSeule } from "../../flux/trace";
import type { Point } from "../../gestes";
import type { AgentNomme } from "../../notifier";
import type { ProjectSync } from "../../sync";
import Icone from "../Icone";
import MenuBouton from "../MenuBouton";
import Dessin, { type GestesDessin } from "./Dessin";
import Lancement from "./Lancement";
import PanneauEtape, { TetePanneau } from "./PanneauEtape";
import VersionsFlux from "./VersionsFlux";
import { titreElement } from "./reglages";
import { fragments, tr, trn } from "../../langues/langue";

/** On relit le flux quand la main se pose. */
const VERIFIER_MS = 350;

type Panneau = { genre: "etape"; id: string } | { genre: "choix"; depuis?: { de: string; sortie: string }; place?: Point } | { genre: "lancer" } | { genre: "versions" };

export default function EditeurFlux(props: {
  sync: ProjectSync;
  flux: Fiche;
  agents: AgentNomme[];
  onRetour: () => void;
  onSuivre: (execution: string) => void;
  onOuvrir: (flux: string) => void;
}) {
  const { sync } = props;
  const id = props.flux.id;
  const [panneau, setPanneau] = createSignal<Panneau | null>(null);
  const [problemes, setProblemes] = createSignal<Probleme[] | null>(null);
  const [message, setMessage] = createSignal<{ texte: string; erreur?: boolean } | null>(null);
  /** Une version d'avant, montrée à la place du flux. */
  const [ancienne, setAncienne] = createSignal<Flux | null>(null);
  let places: Record<string, [number, number]> = {};

  const dire = (texte: string) => setMessage({ texte });
  const agir = async (f: () => Promise<unknown>, fini?: string) => {
    setMessage(null);
    try {
      await f();
      if (fini) dire(fini);
    } catch (e) {
      setMessage({ texte: (e as Error).message, erreur: true });
    }
  };

  // La vérification est au moteur ; une réponse dépassée par une autre se perd.
  let passage = 0;
  const contenu = () => JSON.stringify([nu(props.flux), props.agents.map((a) => a.name), listerFlux(sync.state).map((f) => f.nom)]);
  createEffect(
    on(contenu, () => {
      const moi = ++passage;
      const t = setTimeout(async () => {
        try {
          const v = await api.flux.verifier(sync.projectId, nu(props.flux));
          if (moi !== passage) return;
          setProblemes(v.problemes);
          places = v.places;
        } catch {
          // Le moteur ne répond pas : l'éditeur reste utilisable, sans avis.
        }
      }, VERIFIER_MS);
      onCleanup(() => clearTimeout(t));
    }),
  );
  onCleanup(() => passage++);
  const graves = () => (problemes() ?? []).filter((p) => p.grave);

  const noms = () => props.agents.map((a) => a.name);
  const orphelines = () => (sync.readOnly() || ancienne() ? [] : sansAgent(props.flux, noms()));

  const choisie = () => {
    const p = panneau();
    return p?.genre === "etape" ? (props.flux.noeuds.find((n) => n.id === p.id) ?? null) : null;
  };
  // Retirée par un autre : son panneau se ferme.
  createEffect(() => panneau()?.genre === "etape" && !choisie() && setPanneau(null));
  const choisir = (e: string | null) => setPanneau(e ? { genre: "etape", id: e } : null);

  /** Une étape neuve, ou un morceau tout réglé. */
  const ajouter = (quoi: Sorte | Morceau, depuis?: { de: string; sortie: string }, place?: Point) => {
    const f = props.flux;
    const de = depuis && f.noeuds.find((n) => n.id === depuis.de);
    const p = place ? libre(f.noeuds, place) : de ? placeApres(f, de, depuis.sortie) : placeSeule(f);
    const tout = typeof quoi === "object" ? quoi : null;
    const sorte = tout?.sorte ?? (quoi as Sorte);
    const params = tout ? paramsDuMorceau(tout, de) : paramsNeufs(sorte, props.agents[0]?.name);
    const nom = nomLibre((tout ?? SORTES[sorte]).nom, f.noeuds.map((n) => n.nom));
    let neuve = "";
    sync.edit(
      (d) => (neuve = ajouterEtape(d, id, { sorte, nom, params, ...p }, de ? depuis : undefined)),
      tr("étape ajoutée"),
    );
    if (neuve) choisir(neuve);
  };
  const supprimer = (etape: string) => {
    const n = props.flux.noeuds.find((x) => x.id === etape);
    if (!n || n.sorte === "depart") return dire(tr("Le départ ne se retire pas : un flux commence toujours par lui."));
    sync.edit((d) => supprimerEtape(d, id, etape), tr("étape {nom} retirée", { nom: n.nom }));
    setPanneau(null);
  };
  const gestes: GestesDessin = {
    deplacer: (e, p) => sync.edit((d) => deplacerEtape(d, id, e, p), tr("étape déplacée")),
    relier: (de, sortie, vers) => sync.edit((d) => relier(d, id, de, sortie, vers), tr("étapes reliées")),
    delier: (l) => sync.edit((d) => delier(d, id, l), tr("étapes déliées")),
    supprimer,
    choisirSuite: (de, sortie, place) => setPanneau({ genre: "choix", depuis: { de, sortie }, place }),
  };

  const lancer = (pas = false) => {
    setMessage(null);
    if (graves().length > 0) return montrerProbleme();
    if (entreeDe(props.flux).length > 0) setPanneau({ genre: "lancer" });
    else void agir(async () => props.onSuivre((await api.flux.lancer(sync.projectId, id, {}, pas)).execution));
  };
  const montrerProbleme = () => {
    const p = graves()[0] ?? problemes()?.[0];
    // Le panneau de l'étape le dit déjà, sous le réglage en cause.
    if (p?.noeud) choisir(p.noeud);
    else if (p) setMessage({ texte: p.texte, erreur: p.grave });
  };
  const garder = (niveau: "projet" | "commun", ou: string) =>
    agir(async () => {
      const { version } = await api.flux.garder(sync.projectId, id, niveau);
      dire(version > 1 ? tr("Gardé, version {version} : {ou}", { version, ou }) : tr("Gardé : {ou}", { ou }));
    });
  const dupliquer = () => {
    let neuf = "";
    const nom = nomLibre(props.flux.nom, listerFlux(sync.state).map((f) => f.nom));
    sync.edit((d) => (neuf = creerFlux(d, { ...nu(props.flux), nom })), tr("flux {nom} copié", { nom }));
    if (neuf) props.onOuvrir(neuf);
  };
  const retirer = () => {
    sync.edit((d) => supprimerFlux(d, id), tr("flux {nom} supprimé", { nom: props.flux.nom }));
    props.onRetour();
  };
  const enMarche = () => sync.flux().find((r) => r.flux === id && enCours(r) && r.origine.genre !== "essai");

  return (
    <>
      <div class="flux-barre">
        <button class="icon" aria-label={tr("Tous les flux")} title={tr("Tous les flux")} onClick={props.onRetour}>
          <Icone nom="retour" />
        </button>
        <input
          class="flux-nom"
          aria-label={tr("Nom du flux")}
          placeholder={tr("Sans nom")}
          value={props.flux.nom}
          onChange={(e) => {
            const v = e.currentTarget.value.trim();
            if (v) sync.edit((d) => reglerFlux(d, id, "nom", v), tr("flux renommé"));
            else e.currentTarget.value = props.flux.nom;
          }}
        />
        <Show when={problemes()}>
          {(l) => (
            <Show when={l().length > 0} fallback={<span class="carte-marque marche" role="status">{tr("Prêt")}</span>}>
              <button class={`carte-marque ${graves().length > 0 ? "danger" : "attention"}`} onClick={montrerProbleme}>
                {graves().length > 0 ? tr("{nombre} à corriger", { nombre: graves().length }) : trn(l().length, "{n} avis", "{n} avis")}
              </button>
            </Show>
          )}
        </Show>
        <span class="flux-barre-fin">
          <button class="petit" onClick={() => setPanneau({ genre: "choix" })}>
            <Icone nom="plus" taille={16} />
            {tr("Étape")}
          </button>
          <Show when={enMarche()}>{(r) => <button class="petit" onClick={() => props.onSuivre(r().id)}>{tr("Suivre")}</button>}</Show>
          <button class="petit primary" disabled={props.flux.aValider} onClick={() => lancer()}>
            <Icone nom="lecture" taille={16} />
            {tr("Lancer")}
          </button>
          <MenuBouton icone="points" libelle={tr("Actions du flux")}>
            {(fermer) => {
              const Ligne = (l: { nom: string; agir: () => void }) => (
                <button class="menu-ligne" onClick={() => (fermer(), l.agir())}>
                  {l.nom}
                </button>
              );
              return (
                <>
                  <Ligne
                    nom={tr("Ce qui le lance")}
                    agir={() => choisir(props.flux.noeuds.find((n) => n.sorte === "depart")?.id ?? null)}
                  />
                  <Show when={!props.flux.aValider && entreeDe(props.flux).length === 0}>
                    <Ligne nom={tr("Lancer pas à pas")} agir={() => lancer(true)} />
                  </Show>
                  <Ligne nom={tr("Versions")} agir={() => setPanneau({ genre: "versions" })} />
                  <Ligne nom={tr("Ranger les étapes")} agir={() => sync.edit((d) => ranger(d, id, places), tr("étapes rangées"))} />
                  <Ligne nom={tr("Dupliquer")} agir={dupliquer} />
                  <Show when={!props.flux.aValider}>
                    <Ligne nom={tr("Garder comme modèle du projet")} agir={() => garder("projet", tr("« Nouveau flux » le propose dans ce projet."))} />
                    <Ligne nom={tr("Garder comme modèle pour tous")} agir={() => garder("commun", tr("« Nouveau flux » le propose dans tous tes projets."))} />
                  </Show>
                  <Ligne
                    nom={tr("Partager dans un fichier")}
                    agir={() =>
                      agir(() => partager(props.flux.nom, { projet: sync.projectId, flux: [id] }), tr("Fichier enregistré. Il s'ouvre depuis « Nouveau flux »."))
                    }
                  />
                  <Ligne nom={tr("Supprimer")} agir={retirer} />
                </>
              );
            }}
          </MenuBouton>
        </span>
      </div>
      <Show when={props.flux.aValider}>
        <p class="carte-note flux-a-valider">
          <span>
            <For each={fragments(tr("<b>{auteur}</b> a écrit ce flux. Relis ses étapes avant de le laisser tourner.", { auteur: props.flux.auteurNom || tr("Un agent") }))}>{(f) => (f.balise ? <strong>{f.texte}</strong> : f.texte)}</For>
          </span>
          <button class="petit primary" onClick={() => agir(() => api.flux.valider(sync.projectId, id, sync.actor))}>{tr("Valider")}</button>
        </p>
      </Show>
      <Show when={props.agents.length > 0 && orphelines().length > 0}>
        <div class="carte-note flux-sans-agent" role="group" aria-label={tr("Étapes sans agent")}>
          <span>{trn(orphelines().length, "{n} étape n'a pas d'agent dans ce projet. La confier à :", "{n} étapes n'ont pas d'agent dans ce projet. Les confier à :")}</span>
          <For each={props.agents}>
            {(a) => (
              <button class="petit" onClick={() => sync.edit((d) => confierEtapes(d, props.flux, noms(), a.name), tr("étapes confiées à {nom}", { nom: a.name }))}>
                {a.name}
              </button>
            )}
          </For>
        </div>
      </Show>
      <Show when={message()}>
        {(m) => (
          <p class="carte-note small flux-message" classList={{ error: m().erreur }} role={m().erreur ? "alert" : "status"}>
            <span>{m().texte}</span>
            <button class="icon" aria-label={tr("Fermer le message")} title={tr("Fermer")} onClick={() => setMessage(null)}>
              <Icone nom="fermer" taille={14} />
            </button>
          </p>
        )}
      </Show>
      <div class="flux-atelier" classList={{ "a-panneau": !!panneau() }}>
        <Dessin
          flux={ancienne() ?? props.flux}
          choisi={choisie()?.id ?? null}
          onChoisir={choisir}
          titre={(e) => titreElement(sync.state, e)}
          problemes={ancienne() ? [] : (problemes() ?? [])}
          gestes={sync.readOnly() || ancienne() ? undefined : gestes}
        />
        <Switch>
          <Match when={choisie()?.id} keyed>
            {(e) => (
              <PanneauEtape
                sync={sync}
                flux={props.flux}
                noeud={props.flux.noeuds.find((n) => n.id === e) ?? choisie()!}
                problemes={problemes() ?? []}
                agents={props.agents}
                onFermer={() => setPanneau(null)}
                onSupprimer={() => supprimer(e)}
                onChoisir={choisir}
                onAjouter={(sortie, quoi) => ajouter(quoi, { de: e, sortie })}
              />
            )}
          </Match>
          <Match when={(() => { const p = panneau(); return p?.genre === "choix" ? p : null; })()}>
            {(p) => (
              <aside class="flux-panneau" aria-label={tr("Ajouter une étape")}>
                <TetePanneau
                  titre={tr("Ajouter une étape")}
                  aide={p().depuis ? tr("Après « {etape} »", { etape: props.flux.noeuds.find((n) => n.id === p().depuis!.de)?.nom }) : tr("Tu la relieras ensuite.")}
                  onFermer={() => setPanneau(null)}
                />
                <div class="flux-panneau-corps">
                  <For each={FAMILLES}>
                    {(f) => (
                      <div class="flux-famille">
                        <span class="etiquette">{f.titre}</span>
                        <For each={f.sortes}>
                          {(s) => (
                            <button class="flux-sorte" onClick={() => ajouter(s, p().depuis, p().place)}>
                              <Icone nom={SORTES[s].icone} />
                              <span>
                                <strong>{SORTES[s].nom}</strong>
                                <span class="muted small">{SORTES[s].aide}</span>
                              </span>
                            </button>
                          )}
                        </For>
                      </div>
                    )}
                  </For>
                  <div class="flux-famille">
                    <span class="etiquette">{tr("Du code à ton avis")}</span>
                    <For each={MORCEAUX}>
                      {(m) => (
                        <button class="flux-sorte" onClick={() => ajouter(m, p().depuis, p().place)}>
                          <Icone nom={m.icone} />
                          <span>
                            <strong>{m.titre}</strong>
                            <span class="muted small">{m.aide}</span>
                          </span>
                        </button>
                      )}
                    </For>
                  </div>
                </div>
              </aside>
            )}
          </Match>
          <Match when={panneau()?.genre === "versions"}>
            <VersionsFlux sync={sync} flux={id} contenu={contenu()} onVoir={setAncienne} onFermer={() => setPanneau(null)} />
          </Match>
          <Match when={panneau()?.genre === "lancer"}>
            <aside class="flux-panneau" aria-label={tr("Lancer le flux")}>
              <TetePanneau titre={tr("Lancer")} aide={tr("Ce que le flux demande")} onFermer={() => setPanneau(null)} />
              <div class="flux-panneau-corps">
                <Lancement projet={sync.projectId} flux={props.flux} onLance={props.onSuivre} />
              </div>
            </aside>
          </Match>
        </Switch>
      </div>
    </>
  );
}
