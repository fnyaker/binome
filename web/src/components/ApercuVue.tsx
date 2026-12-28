// La carte Aperçu (docs/apercu.md) : l'application du projet en marche, à la
// taille d'un ordinateur, d'une tablette ou d'un téléphone, et les recettes
// du projet. La dernière version qui marche reste montrée si une nouvelle
// échoue. La page vit sur sa propre origine, ni Binome ni les cartes.

import { For, type JSX, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount } from "solid-js";

import { api } from "../api";
import {
  DONNEES,
  type Execution,
  TAILLES,
  type TableauRecettes,
  type Taille,
  adresseDe,
  apercuDe,
  cadrer,
  demandes,
  dire,
  direEchec,
  enCours,
  enEchec,
  manque,
  quoi,
  relecture,
} from "../apercu";
import { FIL } from "../chat";
import { etroite } from "../ecran";
import { aChoisir, cheminDe, versionsDe } from "../montrees";
import type { AgentNomme } from "../notifier";
import { pareil } from "../pareil";
import type { ProjectSync } from "../sync";
import ActionsCarte from "./ActionsCarte";
import ApercuAccueil from "./ApercuAccueil";
import ApercuAvis, { Suite } from "./ApercuAvis";
import ApercuServices, { EffacerDonnees } from "./ApercuServices";
import ApercuTests, { VersionsMontrees } from "./ApercuTests";
import ApercuVariantes from "./ApercuVariantes";
import Icone, { type NomIcone } from "./Icone";

/** Le journal ouvert se relit à ce rythme tant que la recette tourne. */
const RELECTURE_MS = 1500;
/** Tant que rien ne tourne, le projet se relit : une recette ou une page peut
 * arriver d'un agent. */
const GUET_MS = 3000;
const ICONES: Record<Taille, NomIcone> = { pc: "ecran", tablette: "tablette", telephone: "telephone" };

export default function ApercuVue(props: {
  sync: ProjectSync;
  id: string;
  /** Les agents du projet ; le premier est celui par défaut. */
  agents: AgentNomme[];
  onReglages: () => void;
  /** Comme pour les autres cartes : voir CarteVue. */
  entete: (actions: JSX.Element) => JSX.Element;
  onSupprimer?: () => void;
  repliees?: boolean;
  agrandie?: boolean;
  onAgrandir?: () => void;
  onPleinEcran?: () => void;
}) {
  const projet = props.sync.projectId;
  const recette = () => apercuDe(props.sync.state.elements[props.id] ?? {}) ?? "";
  const [tableau, setTableau] = createSignal<TableauRecettes | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  /** Une demande vient de partir dans le fil. */
  const [demandee, setDemandee] = createSignal(false);
  const [taille, setTaille] = createSignal<Taille>(etroite() ? "telephone" : "pc");
  const [place, setPlace] = createSignal({ largeur: 0, hauteur: 0 });
  const [liste, setListe] = createSignal(false);
  const [historique, setHistorique] = createSignal(false);
  /** La recette dont on regarde les services, sous la barre. */
  const [services, setServices] = createSignal<string | null>(null);
  /** Des données d'essai s'effacent, puis ce qui a été fait. */
  const [remise, setRemise] = createSignal<{ dit: string; finie: boolean } | null>(null);
  const [aEffacer, setAEffacer] = createSignal(false);
  const [suivie, setSuivie] = createSignal<string | null>(null);
  const [journal, setJournal] = createSignal("");
  const [passage, setPassage] = createSignal(0);
  let scene: HTMLDivElement | undefined;

  const lecture = relecture(() => api.recettes.lister(projet));
  const relire = async () => {
    try {
      const t = await lecture.lire();
      setTableau((avant) => pareil(avant, t));
    } catch (e) {
      setErreur((e as Error).message);
    }
  };
  /** Une action : son erreur se montre, l'état revient par le WebSocket. */
  const agir = async (action: () => Promise<unknown>) => {
    setErreur(null);
    setDemandee(false);
    if (remise()?.finie) setRemise(null);
    try {
      await action();
      await relire();
    } catch (e) {
      setErreur((e as Error).message);
    }
  };

  const effacer = async (nom: string) => {
    setRemise({ dit: "Les données d'essai s'effacent, puis tout repart…", finie: false });
    let dit = "";
    await agir(async () => {
      dit = await api.recettes.donnees(projet, nom);
    });
    setRemise(dit ? { dit, finie: true } : null);
  };
  /** Pas deux fois à la fois. */
  const quiEfface = (nom: string) => (remise()?.finie === false ? undefined : () => void effacer(nom));

  const executionDe = (nom: string): Execution | undefined => tableau()?.executions.find((e) => e.recette === nom);
  const execution = () => executionDe(recette());
  /** Celles que les agents ont montrées, la plus récente d'abord. */
  const montrees = createMemo(() => versionsDe(props.sync.montrees(), recette()));
  const [variante, setVariante] = createSignal<string | null>(null);
  const chemin = () => cheminDe(montrees()[0], variante());
  const definition = () => tableau()?.recettes[recette()];
  /** Le panneau du haut ; sans page, les services prennent déjà la place. */
  const panneau = () => (services() === recette() && !adresse() ? null : services());
  const adresse = createMemo(() => adresseDe(tableau()?.adresses ?? {}, execution()));
  // Chaque nouvelle version montrée recharge la page, et le bouton aussi.
  const page = createMemo(
    () => {
      const a = adresse();
      return a ? { adresse: a.replace(/\/$/, "") + chemin(), cle: `${execution()?.montree} ${passage()}` } : null;
    },
    null,
    { equals: (a, b) => a?.cle === b?.cle && a?.adresse === b?.adresse },
  );
  const cadre = () => cadrer(taille(), place().largeur, place().hauteur);
  /** L'agent à qui demander quelque chose. */
  const agent = () => (props.sync.readOnly() ? undefined : props.agents[0]);
  const demander = (texte: string) => {
    setErreur(null);
    setDemandee(props.sync.say(texte, FIL));
    if (!demandee()) setErreur("Pas envoyé : la connexion est coupée.");
  };

  const lireJournal = async (nom: string) => {
    try {
      const texte = await api.recettes.journal(projet, nom);
      if (suivie() === nom) setJournal(texte);
    } catch (e) {
      setJournal((e as Error).message);
    }
  };
  createEffect(
    on([suivie, () => executionDe(suivie() ?? "")?.etat], ([nom]) => {
      if (!nom) return;
      void lireJournal(nom);
      if (!enCours(executionDe(nom))) return;
      const t = setInterval(() => void lireJournal(nom), RELECTURE_MS);
      onCleanup(() => clearInterval(t));
    }),
  );
  const suivre = (nom: string) => {
    setJournal("");
    setSuivie(suivie() === nom ? null : nom);
  };

  const fin = props.sync.surRecettes((executions) => {
    lecture.recevoir(executions);
    const t = tableau();
    // Une recette inconnue : son fichier vient de changer.
    if (t && executions.every((e) => t.recettes[e.recette])) setTableau({ ...t, executions });
    else void relire();
  });
  const mesure = new ResizeObserver(([e]) => setPlace({ largeur: e.contentRect.width, hauteur: e.contentRect.height }));
  const guet = setInterval(() => {
    if (!enCours(execution()) && !execution()?.montree && document.visibilityState === "visible") void relire();
  }, GUET_MS);
  onMount(() => {
    void relire();
    mesure.observe(scene!);
  });
  onCleanup(() => {
    clearInterval(guet);
    fin();
    mesure.disconnect();
  });

  const lancer = (nom: string) => agir(() => api.recettes.lancer(projet, nom));
  const arreter = (nom: string) => agir(() => api.recettes.arreter(projet, nom));
  const puisLancer = (preparer: () => Promise<void>) =>
    agir(async () => {
      await preparer();
      await api.recettes.lancer(projet, recette());
    });

  return (
    <>
      {props.entete(
        <ActionsCarte
          onReglages={props.onReglages}
          onRecharger={adresse() ? () => setPassage(passage() + 1) : undefined}
          agrandie={props.agrandie}
          onAgrandir={props.onAgrandir}
          onPleinEcran={props.onPleinEcran}
          onSupprimer={props.onSupprimer}
          repliees={props.repliees}
        />,
      )}
      <div class="carte-corps apercu">
        <div class="carte-marques">
          <span
            class="carte-marque"
            classList={{ danger: enEchec(execution()), marche: execution()?.etat === "prete" }}
            role="status"
          >
            {dire(execution())}
          </span>
          <Show when={page()}>
            <span class="apercu-tailles" role="group" aria-label="Taille de l'écran">
              <For each={TAILLES}>
                {(t) => (
                  <button
                    class="icon"
                    aria-label={t.libelle}
                    title={t.libelle}
                    aria-pressed={taille() === t.id ? "true" : "false"}
                    onClick={() => setTaille(t.id)}
                  >
                    <Icone nom={ICONES[t.id]} taille={16} />
                  </button>
                )}
              </For>
            </span>
          </Show>
          <span class="apercu-commandes">
            <Show when={definition() && (enCours(execution()) || page())}>
              <button class="carte-marque" title={quoi(definition()!)} onClick={() => lancer(recette())}>
                Relancer
              </button>
            </Show>
            <Show when={enCours(execution()) || execution()?.montree}>
              <button class="carte-marque" onClick={() => arreter(recette())}>
                Arrêter
              </button>
            </Show>
            <Show when={adresse()}>
              <a class="carte-marque" href={adresse()!} target="_blank" rel="noopener noreferrer">
                Ouvrir
              </a>
            </Show>
            <Show when={definition()?.compose && adresse()}>
              <button
                class="carte-marque"
                aria-expanded={panneau() === recette() ? "true" : "false"}
                onClick={() => setServices(panneau() === recette() ? null : recette())}
              >
                Services
              </button>
            </Show>
            <button
              class="carte-marque"
              aria-expanded={historique() ? "true" : "false"}
              onClick={() => {
                setListe(false);
                setHistorique(!historique());
              }}
            >
              Versions
            </button>
            <button class="carte-marque" aria-expanded={liste() ? "true" : "false"} onClick={() => {
                setHistorique(false);
                setListe(!liste());
              }}>
              Recettes
            </button>
          </span>
        </div>

        <Show when={erreur() ?? tableau()?.erreur}>
          <p class="carte-erreurs small" role="alert">
            {erreur() ?? tableau()?.erreur}
          </p>
        </Show>
        <Show when={remise()}>
          {(r) => <p class="carte-note small apercu-remise" role="status">{r().dit}</p>}
        </Show>
        <Show when={demandee() && agent()}>
          {(a) => (
            <p class="carte-note small">
              <span role="status">Demandé à {a().name}, dans le fil.</span>
              <Suite sync={props.sync} agents={props.agents} agent={a().id} />
            </p>
          )}
        </Show>
        <Show when={historique()}>
          <VersionsMontrees projet={projet} versions={montrees()} />
        </Show>
        <Show when={liste() && tableau()}>
          <ul class="apercu-recettes" role="list">
            <For each={Object.entries(tableau()!.recettes)} fallback={
              <SansRecettes
                proposees={tableau()!.proposees}
                onUtiliser={() => agir(() => api.recettes.proposer(projet))}
              />
            }>
              {([nom, r]) => (
                <li>
                  <strong>{nom}</strong>
                  <span class="muted small apercu-commande" title={quoi(r)}>
                    {r.description || quoi(r)}
                  </span>
                  <span class="small">{dire(executionDe(nom))}</span>
                  <Show
                    when={enCours(executionDe(nom)) && (!r.serveur || r.compose)}
                    fallback={
                      <button
                        class="small"
                        disabled={nom === DONNEES && !quiEfface(nom)}
                        aria-label={nom === DONNEES ? "Remettre les données d'essai à zéro" : `Lancer ${nom}`}
                        title={quoi(r)}
                        onClick={() => (nom === DONNEES ? setAEffacer(true) : lancer(nom))}
                      >
                        {nom === DONNEES ? "Remettre à zéro" : "Lancer"}
                      </button>
                    }
                  >
                    <button class="small" aria-label={`Arrêter ${nom}`} onClick={() => arreter(nom)}>
                      Arrêter
                    </button>
                  </Show>
                  <Show when={r.compose}>
                    <button
                      class="small"
                      aria-label={`Services de ${nom}`}
                      aria-expanded={services() === nom ? "true" : "false"}
                      onClick={() => setServices(services() === nom ? null : nom)}
                    >
                      Services
                    </button>
                  </Show>
                  <Show when={executionDe(nom)}>
                    <button
                      class="small"
                      aria-label={`Journal de ${nom}`}
                      aria-expanded={suivie() === nom ? "true" : "false"}
                      onClick={() => suivre(nom)}
                    >
                      Journal
                    </button>
                  </Show>
                </li>
              )}
            </For>
          </ul>
        </Show>
        <Show when={aEffacer()}>
          <EffacerDonnees
            services={!!definition()?.compose}
            onAnnuler={() => setAEffacer(false)}
            onEffacer={() => {
              setAEffacer(false);
              void effacer(recette());
            }}
          />
        </Show>
        <Show when={suivie()}>
          <pre class="apercu-journal mono small" aria-label={`Journal de ${suivie()}`}>
            {journal() || "Rien d'écrit."}
          </pre>
        </Show>

        <Show when={panneau()} keyed>
          {(nom) => (
            <ApercuServices projet={projet} recette={nom} execution={executionDe(nom)} lectureSeule={props.sync.readOnly()} onEffacer={quiEfface(nom)} />
          )}
        </Show>

        <Show when={enEchec(execution()) && !tableau()?.erreur}>
          <div class="apercu-echec" role="alert">
            <Show when={page()}>
              <p class="small">{direEchec(execution()!)}</p>
            </Show>
            <Show when={manque(execution()!.resume)}>{(m) => <p>{m()}</p>}</Show>
            <pre class="mono small">{execution()!.resume}</pre>
            <div class="apercu-avis-ligne">
              <button
                class="small"
                aria-expanded={suivie() === recette() ? "true" : "false"}
                onClick={() => suivre(recette())}
              >
                Journal complet
              </button>
              <Show when={page() && agent()}>
                <button
                  class="small"
                  onClick={() => demander(demandes.corriger(recette(), execution()!.resume ?? ""))}
                >
                  Demander à {agent()!.name} de corriger
                </button>
              </Show>
            </div>
          </div>
        </Show>
        <div class="apercu-scene" ref={scene}>
          <Show
            when={page()}
            keyed
            fallback={
              <Show when={tableau()} fallback={<div class="carte-figee">Chargement…</div>}>
                <ApercuAccueil
                  projet={projet}
                  recette={recette()}
                  tableau={tableau()!}
                  execution={execution()}
                  agent={agent()?.name ?? null}
                  lectureSeule={props.sync.readOnly()}
                  onLancer={() => lancer(recette())}
                  onEffacer={quiEfface(recette())}
                  onDefinir={(c) => puisLancer(() => api.recettes.definir(projet, recette(), c))}
                  onProposer={(dossier) => puisLancer(() => api.recettes.proposer(projet, dossier))}
                  onDemander={demander}
                />
              </Show>
            }
          >
            {(p) => (
              <iframe
                class="apercu-page"
                title={`Aperçu de ${recette()}`}
                sandbox="allow-scripts allow-same-origin allow-forms allow-modals"
                src={p.adresse}
                style={{
                  width: `${cadre().largeur}px`,
                  height: `${cadre().hauteur}px`,
                  transform: `translateX(-50%) scale(${cadre().echelle})`,
                }}
              />
            )}
          </Show>
        </div>
        <Show when={page() && !props.sync.readOnly() && aChoisir(montrees()[0])}>
          <ApercuVariantes
            projet={projet}
            version={montrees()[0]}
            regardee={chemin()}
            onRegarder={setVariante}
            onGarder={(id) => {
              if (!props.sync.avis(recette(), "bon", "", [], id)) setErreur("Pas envoyé : la connexion est coupée.");
            }}
          />
        </Show>
        <Show when={montrees()[0]}>
          {(v) => <ApercuTests projet={projet} version={v()} lectureSeule={props.sync.readOnly()} />}
        </Show>
        <Show when={page() && execution()?.interlocuteur && !props.sync.readOnly()}>
          <ApercuAvis sync={props.sync} agents={props.agents} execution={execution()!} taille={taille()} aChoisir={aChoisir(montrees()[0])} />
        </Show>
      </div>
    </>
  );
}

/** La liste des recettes tant que le projet n'en a pas : ce que Binome propose. */
function SansRecettes(props: { proposees: TableauRecettes["proposees"]; onUtiliser: () => void }) {
  return (
    <Show
      when={props.proposees}
      fallback={
        <li class="muted small">
          Une recette est une commande du projet qui a un nom : tester, construire, montrer… Il n'y en a pas encore.
        </li>
      }
    >
      {(proposees) => (
        <>
          <li class="muted small">D'après les fichiers du projet, Binome propose :</li>
          <For each={Object.entries(proposees())}>
            {([nom, r]) => (
              <li>
                <strong>{nom}</strong>
                <span class="mono small apercu-commande" title={quoi(r)}>
                  {quoi(r)}
                </span>
              </li>
            )}
          </For>
          <li>
            <button class="small" onClick={props.onUtiliser}>
              Utiliser ces recettes
            </button>
          </li>
        </>
      )}
    </Show>
  );
}
