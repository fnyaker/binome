// Une exécution d'un flux (docs/flux.md § 6), en direct puis après : le dessin
// se colore, une étape choisie montre ce qu'elle a reçu et ce qu'elle a donné.

import { For, Show, createEffect, createMemo, createSignal, on, onCleanup } from "solid-js";

import { texteDe, etapes as etapesDe } from "../../activite";
import { api } from "../../api";
import { avantElles, departsPossibles, prets } from "../../flux/rejouer";
import { type Flux, type Noeud, depart, estDuCode, fluxDe, nu } from "../../flux/modele";
import { type Etape, type Passage, type Recit, direDuree, direEtape, direEtat, direOrigine, enCours, enTexte, questions, recu } from "../../flux/recits";
import type { ProjectSync } from "../../sync";
import Icone from "../Icone";
import Dessin from "./Dessin";
import { TetePanneau } from "./PanneauEtape";
import QuestionFlux from "./Question";
import Rejouer from "./Rejouer";
import { titreElement } from "./reglages";
import { fragments, region, tr } from "../../langues/langue";

/** Entre deux relectures des valeurs, pendant qu'il tourne. */
const RELIRE_MS = 200;

/** L'heure qui passe, tant que quelque chose tourne. */
export function creerHeure(tourne: () => boolean) {
  const [heure, setHeure] = createSignal(Date.now());
  createEffect(() => {
    if (!tourne()) return;
    setHeure(Date.now());
    const t = setInterval(() => setHeure(Date.now()), 1000);
    onCleanup(() => clearInterval(t));
  });
  return heure;
}

export const dureeDe = (r: { debut: string; duree?: number }, heure: number): string =>
  direDuree(r.duree ?? Math.max(0, (heure - Date.parse(r.debut)) / 1000));

/** De quoi elle est la reprise ; `depuis` : l'étape où elle repart. */
const direRejoue = (depuis: string | undefined): string =>
  depuis === undefined
    ? tr("Rejoue <a>une exécution d'avant</a>.")
    : tr("Rejoue <a>une exécution d'avant</a>, à partir de « {nom} ».", { nom: depuis });

export function EtatRecit(props: { recit: Recit }) {
  const ton = () => {
    // Une question ou une étape prête passe devant l'état : il se dit autrement.
    if (enCours(props.recit)) return direEtat(props.recit) !== direEtat({ etat: props.recit.etat, demandes: [] }) ? "attention" : "encours";
    return { reussie: "marche", refusee: "attention", echouee: "danger" }[props.recit.etat as string] ?? "";
  };
  return <span class={`carte-marque ${ton()}`}>{direEtat(props.recit)}</span>;
}

function Valeur(props: { nom: string; valeur: unknown; erreur?: boolean; titre?: (element: string) => string }) {
  /** Une étape « Écrire » rend l'élément écrit : on dit lequel. */
  const lisible = () => {
    const v = props.valeur as { element?: unknown } | null | undefined;
    const seul = typeof v === "object" && v && typeof v.element === "string" && Object.keys(v).length === 1;
    return seul && props.titre ? tr("Écrit dans « {titre} »", { titre: props.titre(v.element as string) }) : enTexte(v);
  };
  return (
    <Show when={lisible()}>
      {(t) => (
        <div class="flux-reglage">
          <span class="muted small">{props.nom}</span>
          <pre class="flux-valeur" classList={{ error: props.erreur }}>
            {t()}
          </pre>
        </div>
      )}
    </Show>
  );
}

export default function SuiviFlux(props: {
  sync: ProjectSync;
  execution: string;
  onRetour: () => void;
  onModifier: (flux: string) => void;
  onSuivre: (execution: string) => void;
}) {
  const { sync } = props;
  const [detail, setDetail] = createSignal<Recit | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [choisie, setChoisie] = createSignal<string | null>(null);
  const [passage, setPassage] = createSignal<number | null>(null);
  /** On prépare un rejeu, à partir de cette étape s'il y en a une. */
  const [rejeu, setRejeu] = createSignal<{ depuis: string | null } | null>(null);
  const vif = () => sync.flux().find((r) => r.id === props.execution);
  const recit = (): Recit | null => vif() ?? detail();
  const relire = async () => {
    const e = props.execution;
    try {
      const r = await api.flux.recit(sync.projectId, e);
      if (e === props.execution) setDetail(r);
    } catch (x) {
      setErreur((x as Error).message);
    }
  };
  createEffect(
    on(
      () => props.execution,
      () => {
        setDetail(null);
        setErreur(null);
        setChoisie(null);
        setRejeu(null);
        void relire();
      },
    ),
  );
  // Les annonces du moteur sont courtes : les valeurs se relisent.
  createEffect(
    on(
      vif,
      (r) => {
        if (!r) return;
        const t = setTimeout(relire, RELIRE_MS);
        onCleanup(() => clearTimeout(t));
      },
      { defer: true },
    ),
  );
  const heure = creerHeure(() => !!recit() && enCours(recit()!));

  const agir = async (f: () => Promise<unknown>) => {
    setErreur(null);
    try {
      await f();
    } catch (x) {
      setErreur((x as Error).message);
    }
  };
  const definition = createMemo<Flux | null>(() => {
    const r = detail();
    if (r?.definition) return r.definition;
    const f = recit() && fluxDe(sync.state, recit()!.flux);
    return f ? nu(f) : null;
  });
  const etats = createMemo((): Record<string, Etape> => {
    const r = recit();
    const d = definition();
    const debut = d && depart(d);
    if (!r || !debut) return r?.etapes ?? {};
    // Le moteur ne raconte pas le départ : il a donné ce qu'on lui a dit.
    const passage: Passage = { debut: r.debut, duree: 0, branche: "sortie", sortie: recu(detail()?.entree, true) };
    return { [debut.id]: { etat: "finie", fois: 1, passages: [passage] }, ...r.etapes };
  });
  const noeud = (): Noeud | undefined => definition()?.noeuds.find((n) => n.id === choisie());
  const passages = () => {
    const id = choisie();
    if (!id) return [];
    const [complets, vifs] = [detail()?.etapes[id]?.passages ?? [], etats()[id]?.passages ?? []];
    return vifs.length > complets.length ? vifs : complets;
  };
  const vu = () => passages()[passage() ?? passages().length - 1];
  /** Ce que l'agent écrit, mot à mot. */
  const ecrit = () => {
    const m = vu()?.message && sync.chat().messages.find((x) => x.id === vu()!.message);
    if (!m) return null;
    return etapesDe(m).map(texteDe).filter(Boolean).join("\n\n");
  };
  const titre = (e: string) => titreElement(sync.state, e);
  /** Le flux tel qu'il est maintenant. */
  const actuel = () => (recit() && fluxDe(sync.state, recit()!.flux)) || null;
  const existe = () => !!actuel();
  const rejouable = () => existe() && !!detail() && !enCours(recit()!) && recit()!.origine.genre !== "essai";
  const attendent = () => (definition() && recit() ? prets(definition()!, recit()!) : []);
  const dernier = (id: string) => (detail()?.etapes[id] ?? etats()[id])?.passages.at(-1);
  const avancer = (voulu: { etape: string } | { tout: true }) => agir(() => api.flux.avancer(sync.projectId, props.execution, voulu));
  /** Une étape prête : ce qui vient d'être donné, ce qu'elle va recevoir. */
  const Prete = (p: { etape: Noeud }) => (
    <div class="permission-card flux-question" role="group" aria-label={tr("Étape prête : {nom}", { nom: p.etape.nom })}>
      <span class="flux-question-tete">
        <strong>{p.etape.nom}</strong>
        <span class="muted small">{tr("Prête à partir")}</span>
      </span>
      <For each={avantElles(definition()!, etats(), p.etape.id)}>
        {(n) => <Valeur nom={tr("« {nom} » a donné", { nom: n.nom })} valeur={dernier(n.id)?.sortie ?? dernier(n.id)?.erreur} titre={titre} />}
      </For>
      <Valeur nom={tr("Elle va recevoir")} valeur={recu(dernier(p.etape.id)?.entree)} />
      <Show when={p.etape.sorte === "script" && !p.etape.params.entree && estDuCode(p.etape)}>
        <span class="muted small">{tr("Elle va recevoir tout ce que le flux a déjà donné.")}</span>
      </Show>
      <span class="flux-gestes">
        <button class="petit primary" onClick={() => avancer({ etape: p.etape.id })}>{tr("Avancer")}</button>
        <button class="petit" title={tr("Sans plus s'arrêter à chaque étape")} onClick={() => avancer({ tout: true })}>{tr("Dérouler le reste")}</button>
      </span>
    </div>
  );
  const siennes = () => questions(sync.flux()).filter((q) => q.execution === props.execution);

  return (
    <>
      <div class="flux-barre">
        <button class="icon" aria-label={tr("Retour")} title={tr("Retour")} onClick={props.onRetour}>
          <Icone nom="retour" />
        </button>
        <strong class="flux-titre">{recit()?.nom ?? ""}</strong>
        <Show when={recit()}>
          {(r) => (
            <span class="flux-etat" role="status">
              <EtatRecit recit={r()} />
              <span class="muted small mono">{dureeDe(r(), heure())}</span>
            </span>
          )}
        </Show>
        <span class="flux-barre-fin">
          <Show when={existe()}>
            <button class="petit" onClick={() => props.onModifier(recit()!.flux)}>{tr("Modifier")}</button>
          </Show>
          <Show
            when={recit() && enCours(recit()!)}
            fallback={
              <Show when={rejouable()}>
                <button class="petit" title={tr("Avec les mêmes valeurs")} onClick={() => setRejeu({ depuis: null })}>{tr("Rejouer")}</button>
              </Show>
            }
          >
            <button class="petit danger" onClick={() => agir(() => api.flux.arreter(sync.projectId, props.execution))}>
              <Icone nom="stop" taille={16} />
              {tr("Arrêter")}
            </button>
          </Show>
        </span>
      </div>
      <Show when={erreur()}>
        <p class="carte-erreurs small" role="alert">
          {erreur()}
        </p>
      </Show>
      <div class="flux-atelier a-panneau suivi">
        <Show when={definition()} fallback={<p class="flux-defile muted">{detail() ? tr("Ce flux a été supprimé.") : tr("Chargement…")}</p>}>
          {(f) => <Dessin flux={f()} choisi={choisie()} onChoisir={(id) => (setPassage(null), setRejeu(null), setChoisie(id))} titre={titre} etats={etats()} />}
        </Show>
        <Show
          when={!rejeu() || !rejouable()}
          fallback={
            <Rejouer projet={sync.projectId} recit={detail()!} flux={actuel()!} depuis={rejeu()!.depuis} onLance={props.onSuivre} onFermer={() => setRejeu(null)} />
          }
        >
        <aside class="flux-panneau" aria-label={tr("Détail")}>
          <Show
            when={noeud()}
            fallback={
              <div class="flux-panneau-corps">
                <For each={siennes()}>{(q) => <QuestionFlux sync={sync} question={q} />}</For>
                <For each={attendent()}>{(e) => <Prete etape={e} />}</For>
                <Show when={recit()}>
                  {(r) => (
                    <>
                      <p class="muted small">
                        {tr("Lancé {origine}, {date}.", { origine: direOrigine(r().origine, r().nom), date: new Date(r().debut).toLocaleString(region(), { dateStyle: "medium", timeStyle: "short" }) })}
                        <Show when={r().rejoue}>
                          {(j) => (
                            <For each={fragments(direRejoue(definition()?.noeuds.find((n) => n.id === j().depuis)?.nom))}>
                              {(f) => (f.balise ? <button class="lien-fichier" onClick={() => props.onSuivre(j().execution)}>{f.texte}</button> : f.texte)}
                            </For>
                          )}
                        </Show>
                      </p>
                      <Valeur nom={tr("Pourquoi")} valeur={r().erreur} erreur />
                      <Valeur nom={tr("Résultat")} valeur={detail()?.sortie ?? r().sortie} titre={titre} />
                      <Valeur nom={tr("Au lancement")} valeur={recu(detail()?.entree, true)} />
                      <p class="muted small">{tr("Choisis une étape pour voir ce qu'elle a reçu et donné.")}</p>
                    </>
                  )}
                </Show>
              </div>
            }
          >
            {(n) => (
              <>
                <TetePanneau titre={n().nom} aide={etats()[n().id] ? direEtape(etats()[n().id]) : tr("Pas encore passé par là")} onFermer={() => setChoisie(null)} />
                <div class="flux-panneau-corps">
                  <For each={siennes().filter((q) => q.etape === n().id)}>{(q) => <QuestionFlux sync={sync} question={q} />}</For>
                  <Show when={attendent().find((e) => e.id === n().id)}>{(e) => <Prete etape={e()} />}</Show>
                  <Show when={passages().length > 1}>
                    <span class="flux-puces" role="group" aria-label={tr("Passages")}>
                      <For each={passages()}>
                        {(_, i) => (
                          <button class="puce" aria-pressed={i() === (passage() ?? passages().length - 1) ? "true" : "false"} onClick={() => setPassage(i())}>
                            {i() + 1 + (etats()[n().id]?.fois ?? passages().length) - passages().length}
                          </button>
                        )}
                      </For>
                    </span>
                  </Show>
                  <Show when={vu()}>
                    {(p) => (
                      <>
                        <span class="muted small">
                          {p().repris ? tr("Repris tel quel : elle ne s'est pas refaite.") : p().duree === undefined ? tr("Depuis {duree}", { duree: dureeDe(p(), heure()) }) : tr("En {duree}", { duree: direDuree(p().duree!) })}
                        </span>
                        <Valeur nom={tr("Pourquoi")} valeur={p().erreur} erreur />
                        <Show when={p().sortie === undefined && !p().erreur}>
                          <Valeur nom={tr("Elle écrit")} valeur={ecrit()} />
                        </Show>
                        <Valeur nom={tr("Donné")} valeur={p().sortie} titre={titre} />
                        <Valeur nom={tr("Reçu")} valeur={recu(p().entree)} />
                      </>
                    )}
                  </Show>
                  <Show when={rejouable() && departsPossibles(actuel()!, detail()!.etapes).some((e) => e.id === n().id)}>
                    <button class="petit" onClick={() => setRejeu({ depuis: n().id })}>{tr("Repartir d'ici")}</button>
                  </Show>
                </div>
              </>
            )}
          </Show>
        </aside>
        </Show>
      </div>
    </>
  );
}

