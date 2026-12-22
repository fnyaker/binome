// La carte Aperçu (docs/apercu.md) : l'application du projet en marche, à la
// taille d'un ordinateur, d'une tablette ou d'un téléphone, et les recettes
// du projet. La dernière version qui marche reste montrée si une nouvelle
// échoue. La page vit sur sa propre origine, ni Binome ni les cartes.

import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount } from "solid-js";

import { api } from "../api";
import { type Execution, TAILLES, type TableauRecettes, type Taille, adresseDe, apercuDe, cadrer, dire, enCours, relecture } from "../apercu";
import type { ProjectSync } from "../sync";

/** Le journal ouvert se relit à ce rythme tant que la recette tourne. */
const RELECTURE_MS = 1500;

export default function ApercuVue(props: {
  sync: ProjectSync;
  id: string;
  onReglages: () => void;
  agrandie?: boolean;
  onAgrandir?: () => void;
  onPleinEcran?: () => void;
}) {
  const projet = props.sync.projectId;
  const recette = () => apercuDe(props.sync.state.elements[props.id] ?? {}) ?? "";
  const [tableau, setTableau] = createSignal<TableauRecettes | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [taille, setTaille] = createSignal<Taille>("pc");
  const [place, setPlace] = createSignal({ largeur: 0, hauteur: 0 });
  const [liste, setListe] = createSignal(false);
  const [suivie, setSuivie] = createSignal<string | null>(null);
  const [journal, setJournal] = createSignal("");
  const [passage, setPassage] = createSignal(0);
  let scene: HTMLDivElement | undefined;

  const lecture = relecture(() => api.recettes.lister(projet));
  const relire = async () => {
    try {
      setTableau(await lecture.lire());
    } catch (e) {
      setErreur((e as Error).message);
    }
  };
  /** Une action : son erreur se montre, l'état revient par le WebSocket. */
  const agir = async (action: () => Promise<unknown>) => {
    setErreur(null);
    try {
      await action();
      await relire();
    } catch (e) {
      setErreur((e as Error).message);
    }
  };

  const executionDe = (nom: string): Execution | undefined => tableau()?.executions.find((e) => e.recette === nom);
  const execution = () => executionDe(recette());
  const definition = () => tableau()?.recettes[recette()];
  const adresse = createMemo(() => adresseDe(tableau()?.adresses ?? {}, execution()));
  // Chaque nouvelle version montrée recharge la page, et le bouton aussi.
  const page = createMemo(
    () => {
      const a = adresse();
      return a ? { adresse: a, cle: `${execution()?.montree} ${passage()}` } : null;
    },
    null,
    { equals: (a, b) => a?.cle === b?.cle && a?.adresse === b?.adresse },
  );
  const cadre = () => cadrer(taille(), place().largeur, place().hauteur);
  const ancienne = () => {
    const e = execution();
    return !!e?.montree && e.montree !== e.id;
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
  const mesure = new ResizeObserver(([e]) =>
    setPlace({ largeur: e.contentRect.width, hauteur: e.contentRect.height }),
  );
  onMount(() => {
    void relire();
    mesure.observe(scene!);
  });
  onCleanup(() => {
    fin();
    mesure.disconnect();
  });

  const sans = (e: Event) => e.stopPropagation();
  const lancer = (nom: string) => agir(() => api.recettes.lancer(projet, nom));
  const arreter = (nom: string) => agir(() => api.recettes.arreter(projet, nom));

  return (
    <div class="carte-corps apercu">
      <div class="carte-marques" onPointerDown={sans}>
        <span
          class="carte-marque"
          classList={{ danger: ["echouee", "trop-longue"].includes(execution()?.etat ?? "") }}
          role="status"
        >
          {dire(execution())}
        </span>
        <span class="apercu-tailles" role="group" aria-label="Taille de l'écran">
          <For each={TAILLES}>
            {(t) => (
              <button class="small" aria-pressed={taille() === t.id ? "true" : "false"} onClick={() => setTaille(t.id)}>
                {t.libelle}
              </button>
            )}
          </For>
        </span>
        <span class="carte-actions">
          <Show when={definition()}>
            <button class="small" title={definition()!.commande} onClick={() => lancer(recette())}>
              {enCours(execution()) ? "Relancer" : "Lancer"}
            </button>
          </Show>
          <Show when={enCours(execution()) || execution()?.montree}>
            <button class="small" onClick={() => arreter(recette())}>
              Arrêter
            </button>
          </Show>
          <Show when={adresse()}>
            <button class="small" onClick={() => setPassage(passage() + 1)}>
              Recharger
            </button>
            <a class="small" href={adresse()!} target="_blank" rel="noopener noreferrer">
              Ouvrir
            </a>
          </Show>
          <button class="small" aria-expanded={liste() ? "true" : "false"} onClick={() => setListe(!liste())}>
            Recettes
          </button>
          <button class="small" onClick={props.onReglages}>
            Réglages
          </button>
          <Show when={props.onAgrandir}>
            <button class="small" aria-pressed={props.agrandie ? "true" : "false"} onClick={() => props.onAgrandir?.()}>
              {props.agrandie ? "Réduire" : "Agrandir"}
            </button>
            <button class="small" onClick={() => props.onPleinEcran?.()}>
              Plein écran
            </button>
          </Show>
        </span>
      </div>

      <Show when={erreur() ?? tableau()?.erreur}>
        <p class="carte-erreurs small" role="alert">
          {erreur() ?? tableau()?.erreur}
        </p>
      </Show>
      <Show when={liste() && tableau()}>
        <ul class="apercu-recettes" role="list" onPointerDown={sans}>
          <For
            each={Object.entries(tableau()!.recettes)}
            fallback={<li class="muted small">Le projet n'a pas encore de recettes.</li>}
          >
            {([nom, r]) => (
              <li>
                <strong>{nom}</strong>
                <span class="muted small apercu-commande" title={r.commande}>
                  {r.description || r.commande}
                </span>
                <span class="small">{dire(executionDe(nom))}</span>
                <Show
                  when={enCours(executionDe(nom)) && !r.serveur}
                  fallback={
                    <button class="small" aria-label={`Lancer ${nom}`} title={r.commande} onClick={() => lancer(nom)}>
                      Lancer
                    </button>
                  }
                >
                  <button class="small" aria-label={`Arrêter ${nom}`} onClick={() => arreter(nom)}>
                    Arrêter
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
        <Show when={suivie()}>
          <pre class="apercu-journal mono small" aria-label={`Journal de ${suivie()}`} onPointerDown={sans}>
            {journal() || "Rien d'écrit."}
          </pre>
        </Show>
      </Show>

      <Show when={["echouee", "trop-longue"].includes(execution()?.etat ?? "")}>
        <div class="apercu-echec" role="alert" onPointerDown={sans}>
          <Show when={ancienne()}>
            <p class="small">La nouvelle version ne démarre pas : voici la dernière qui marche.</p>
          </Show>
          <pre class="mono small">{execution()!.resume}</pre>
        </div>
      </Show>
      <div class="apercu-scene" ref={scene}>
        <Show
          when={page()}
          keyed
          fallback={
            <div class="carte-figee">
              <Show when={tableau()}>
                <Accueil
                  recette={recette()}
                  tableau={tableau()!}
                  execution={execution()}
                  onLancer={() => lancer(recette())}
                  onProposer={() => agir(() => api.recettes.proposer(projet))}
                />
              </Show>
            </div>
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
    </div>
  );
}

/** Ce que montre la carte tant qu'aucune version ne répond : quoi faire. */
function Accueil(props: {
  recette: string;
  tableau: TableauRecettes;
  execution: Execution | undefined;
  onLancer: () => void;
  onProposer: () => void;
}) {
  const definition = () => props.tableau.recettes[props.recette];
  return (
    <Show
      when={!enCours(props.execution)}
      fallback={<p>L'application démarre…</p>}
    >
      <Show
        when={definition()}
        fallback={
          <Show
            when={props.tableau.proposees}
            fallback={
              <p>
                Le projet n'a pas de recette « {props.recette} ». Un agent peut l'écrire dans{" "}
                <span class="mono">.binome/recettes.json</span>.
              </p>
            }
          >
            <p>Le projet n'a pas encore de recettes. D'après ses fichiers, Binome propose :</p>
            <ul class="apercu-recettes" role="list">
              <For each={Object.entries(props.tableau.proposees!)}>
                {([nom, r]) => (
                  <li>
                    <strong>{nom}</strong>
                    <span class="mono small">{r.commande}</span>
                  </li>
                )}
              </For>
            </ul>
            <button class="primary" onPointerDown={(e) => e.stopPropagation()} onClick={props.onProposer}>
              Utiliser ces recettes
            </button>
          </Show>
        }
      >
        <p>
          L'application ne tourne pas. Commande : <span class="mono">{definition()!.commande}</span>
        </p>
        <button class="primary" onPointerDown={(e) => e.stopPropagation()} onClick={props.onLancer}>
          Lancer l'application
        </button>
      </Show>
    </Show>
  );
}
