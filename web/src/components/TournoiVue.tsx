// La carte Tournoi (docs/tournoi.md) : écrire une tâche, choisir les modèles,
// suivre leur course, comparer leur travail et garder le meilleur.

import { type JSX, For, Match, Show, Switch, createEffect, createMemo, createResource, createSignal, on, onCleanup } from "solid-js";

import { enCeMoment } from "../activite";
import { type ProjectAgent, api } from "../api";
import { type Changement, type Paire, bilan } from "../code";
import { codeApi } from "../codeApi";
import type { Copie } from "../copies";
import { errorText } from "../dossiers";
import { coutDe, jetons, jetonsDe, temps } from "../equipe";
import { listerFlux } from "../flux/modele";
import * as S from "../schema";
import type { ProjectSync } from "../sync";
import {
  type Coureur,
  type Preparation,
  ETATS,
  JUGE_LIVRE,
  MAX_COUREURS,
  aRanger,
  distinctions,
  empechement,
  estTournoi,
  preparationDe,
  saCopie,
  sansCoureur,
  tournoiDe,
} from "../tournoi";
import ActionsCarte, { type PropsActions } from "./ActionsCarte";
import ChampSecours from "./ChampSecours";
import { Choix, Confirmer } from "./Champs";
import { LignesChangees } from "./CodeChangements";
import { suivreCopies } from "./CodeCopies";
import CodeDiff, { Bilan } from "./CodeDiff";
import Icone from "./Icone";
import "../code.css";
import "../reglages.css";
import "../tournoi.css";
import { tr, trn } from "../langues/langue";

export default function TournoiVue(
  props: PropsActions & {
    sync: ProjectSync;
    id: string;
    agents: ProjectAgent[];
    entete: (actions: JSX.Element) => JSX.Element;
  },
) {
  const { sync } = props;
  const code = codeApi(sync.projectId);
  const el = () => sync.state.elements[props.id];
  const tournoi = createMemo(() => (el() && estTournoi(el()) ? tournoiDe(el()) : null));
  const enCours = () => !!tournoi() && tournoi()!.etat !== "fini";
  const [refait, setRefait] = createSignal(false);
  createEffect(on(enCours, (oui) => oui && setRefait(false)));

  const [envoi, setEnvoi] = createSignal(false);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const faire = async (geste: () => Promise<unknown>) => {
    setEnvoi(true);
    setErreur(null);
    try {
      await geste();
    } catch (e) {
      setErreur(errorText(e));
    }
    setEnvoi(false);
  };

  // ---- Préparer --------------------------------------------------------------

  const [decouverte] = createResource(() => api.harnesses().catch(() => null));
  const [reglages] = createResource(() => api.settings().catch(() => null));
  const actifs = () => (decouverte.latest?.harnesses ?? []).filter((h) => reglages.latest?.harnesses[h.id]?.enabled ?? true);
  /** Deux au départ : tous les harness d'abord, sinon deux fois le même. */
  const defaut = () => {
    const ids = actifs().map((h) => h.id);
    return [ids[0], ids[1] ?? ids[0]].filter(Boolean).map((harness) => ({ harness, model: null, effort: null }));
  };
  const Preparer = () => {
    const [p, setP] = createSignal<Preparation>(preparationDe(el(), defaut()));
    const garder = (change: Partial<Preparation>) => {
      setP({ ...p(), ...change });
      sync.edit((d) => S.ecrireEtatCarte(d, props.id, "preparation", p()), tr("état de la carte"), `tournoi ${props.id}`);
    };
    const manque = () => empechement(p());
    const lancer = () =>
      faire(async () => {
        await api.tournoi.lancer(sync.projectId, props.id, p());
        sync.edit((d) => S.ecrireEtatCarte(d, props.id, "preparation", null), tr("état de la carte"));
      });
    const juges = () => [
      { valeur: "", libelle: tr("Moi seul") },
      { valeur: JUGE_LIVRE, libelle: tr("Un agent neuf compare, je décide") },
      ...listerFlux(sync.state).map((f) => ({ valeur: f.nom, libelle: tr("Flux « {nom} »", { nom: f.nom }) })),
    ];
    return (
      <form
        class="tournoi-preparer"
        onSubmit={(e) => {
          e.preventDefault();
          if (!manque() && !envoi()) void lancer();
        }}
      >
        <p class="muted small">{tr("Chaque modèle fait la même tâche en même temps, dans sa copie du projet. Rien n'entre dans le projet avant ton choix.")}</p>
        <label class="tournoi-champ">
          <span class="etiquette">{tr("La tâche")}</span>
          <textarea
            rows="3"
            placeholder={tr("Ce que chacun doit faire, en entier : aucun ne pose de question.")}
            value={p().consigne}
            onInput={(e) => garder({ consigne: e.currentTarget.value })}
          />
        </label>
        <section>
          <h4 class="etiquette">{tr("Les modèles")}</h4>
          <ChampSecours
            label={tr("Les modèles du tournoi")}
            mot={tr("modèle")}
            max={MAX_COUREURS}
            repeter
            harness={actifs()}
            valeur={p().coureurs}
            onChange={(l) => garder({ coureurs: l })}
            onRetirer={p().coureurs.length > 2 ? (i) => garder({ coureurs: sansCoureur(p().coureurs, i) }) : null}
          />
        </section>
        <div class="tournoi-champ">
          <span class="etiquette">{tr("Qui départage")}</span>
          <Choix label={tr("Qui départage")} valeur={p().juge} options={juges()} onChange={(juge) => garder({ juge })} />
          <Show when={p().juge}>
            <label class="tournoi-seul">
              <input type="checkbox" checked={p().seul} onChange={(e) => garder({ seul: e.currentTarget.checked })} />
              <span>
                {tr("Son choix entre aussitôt dans le projet")}{" "}
                <span class="muted small">{tr("(une version, que tu peux annuler)")}</span>
              </span>
            </label>
          </Show>
        </div>
        <div class="tournoi-gestes">
          <button type="submit" class="primary" disabled={!!manque() || envoi()}>
            {envoi() ? tr("Préparation des copies…") : trn(p().coureurs.length, "Lancer {n} modèle", "Lancer {n} modèles")}
          </button>
          <Show when={tournoi()}>
            <button type="button" onClick={() => setRefait(false)}>{tr("Revenir aux résultats")}</button>
          </Show>
          <span class="muted small">{manque() ?? tr("Chacun fait tout le travail : les coûts s'ajoutent.")}</span>
        </div>
      </form>
    );
  };

  // ---- Comparer --------------------------------------------------------------

  const copies = suivreCopies(sync, code);
  const copieDe = (coureur: Coureur): Copie | undefined => copies.liste()?.find((c) => c.id === saCopie(coureur));
  const activite = createMemo(() => new Map(enCeMoment(props.agents, sync.chat()).map((a) => [a.id, a])));
  const tetes = createMemo(() => distinctions(tournoi()?.coureurs ?? []));
  const [heure, setHeure] = createSignal(Date.now());
  const horloge = setInterval(() => enCours() && setHeure(Date.now()), 1000);
  onCleanup(() => clearInterval(horloge));
  const [vu, setVu] = createSignal<{ coureur: string; fichier: Changement; paire: Paire | null } | null>(null);
  const montrer = (c: Coureur, fichier: Changement) =>
    faire(async () => {
      const coureur = c.id;
      setVu({ coureur, fichier, paire: null });
      const paire = await code.paireCopie(saCopie(c), fichier.chemin).catch((e) => (setVu(null), Promise.reject(e)));
      setVu((v) => (v?.coureur === coureur && v.fichier.chemin === fichier.chemin ? { ...v, paire } : v));
    });
  const [annulable, setAnnulable] = createSignal<number | null>(null);
  const choisir = (c: Coureur) =>
    faire(async () => {
      await api.tournoi.choisir(sync.projectId, props.id, c.id, copieDe(c)?.sceau);
      setAnnulable((await code.versions({}).catch(() => [])).find((v) => v.auteur.id === c.id)?.id ?? null);
      await copies.lire();
    });
  const annuler = (version: number) =>
    faire(async () => {
      const { refuses } = await code.annuler(version, null);
      if (refuses.length > 0) throw new Error(refuses.map((r) => `${r.chemin} : ${r.raison}`).join(" "));
      setAnnulable(null);
    });
  const ranger = (ids: string[]) =>
    faire(async () => {
      for (const id of ids) await code.effacerCopie(id);
      setVu(null);
      await copies.lire();
    });

  const Fiche = (p: { c: Coureur }) => {
    const c = () => p.c;
    const copie = () => copieDe(c());
    const depuis = () => Date.parse(activite().get(c().id)?.depuis ?? "");
    const duree = () => (c().etat === "court" ? (Number.isNaN(depuis()) ? null : Math.max(0, heure() - depuis())) : c().dureeMs || null);
    const choisi = () => tournoi()!.choisi === c().id;
    return (
      <li class="tournoi-coureur" data-etat={c().etat} data-coureur={c().nom} classList={{ choisi: choisi() }}>
        <div class="tournoi-tete">
          <strong>{c().nom}</strong>
          <span class="tournoi-etat small" role="status">
            {c().etat === "court" ? (activite().get(c().id)?.quoi ?? ETATS.court) : ETATS[c().etat]}
          </span>
        </div>
        <Show when={tournoi()!.avis?.coureur === c().id || tetes().has(c().id) || choisi()}>
          <p class="tournoi-marques small">
            <Show when={choisi()}>
              <span class="tournoi-marque garde">{tr("Dans le projet")}</span>
            </Show>
            <Show when={tournoi()!.avis?.coureur === c().id}>
              <span class="tournoi-marque juge">{tr("Choix du juge")}</span>
            </Show>
            <For each={tetes().get(c().id)}>{(m) => <span class="tournoi-marque">{m}</span>}</For>
          </p>
        </Show>
        <dl class="tournoi-mesures">
          <div>
            <dt>{tr("Temps")}</dt>
            <dd class="mono">{duree() === null ? "…" : temps(duree()!)}</dd>
          </div>
          <div>
            <dt>{tr("Coût")}</dt>
            <dd class="mono">{c().etat === "court" ? "…" : coutDe(c().somme)}</dd>
          </div>
          <div>
            <dt>{tr("Jetons")}</dt>
            <dd class="mono">{c().etat === "court" ? "…" : `${c().somme.estimes > 0 ? "≈ " : ""}${jetons(jetonsDe(c().somme))}`}</dd>
          </div>
        </dl>
        <Show when={c().dit}>
          <p class="tournoi-dit small" classList={{ error: c().etat === "echec" }} tabindex="0">
            {c().dit}
          </p>
        </Show>
        <Show
          when={copie()?.fichiers.length}
          fallback={
            <Show when={c().etat !== "court" && !choisi() && copies.liste()}>
              <p class="muted small">{tr("Aucun fichier changé.")}</p>
            </Show>
          }
        >
          <div class="tournoi-fichiers">
            {/* Un seul fichier dit déjà tout sur sa ligne. */}
            <Show when={copie()!.fichiers.length > 1}>
              <p class="small">
                {bilan(copie()!.fichiers).fichiers} <Bilan {...bilan(copie()!.fichiers)} />
              </p>
            </Show>
            <LignesChangees
              l={copie()!.fichiers}
              actif={(f) => vu()?.coureur === c().id && vu()?.fichier.chemin === f}
              onOuvrir={(f) => void montrer(c(), f)}
            />
          </div>
          <Show when={!enCours() && !sync.readOnly()}>
            <button class="court" classList={{ primary: !tournoi()!.choisi }} disabled={envoi()} onClick={() => void choisir(c())}>{tr("Garder ce travail")}</button>
          </Show>
        </Show>
      </li>
    );
  };

  const Resultats = () => {
    const t = () => tournoi()!;
    const reste = () => (t().choisi ? aRanger(t(), copies.liste() ?? []) : []);
    return (
      <>
        <div class="tournoi-entete">
          <p class="tournoi-tache">{t().consigne}</p>
          <Show when={!sync.readOnly()}>
            <div class="tournoi-gestes">
              <Show
                when={enCours()}
                fallback={
                  <>
                    <button class="petit" onClick={() => setRefait(true)}>{tr("Nouveau tournoi")}</button>
                    <Show when={annulable()}>
                      {(v) => (
                        <button class="petit" disabled={envoi()} onClick={() => void annuler(v())}>{tr("Annuler ce choix")}</button>
                      )}
                    </Show>
                    <Show when={reste().length > 0}>
                      <Confirmer
                        nom={trn(reste().length, "Effacer l'autre copie", "Effacer les autres copies")}
                        confirme={tr("Effacer pour de bon")}
                        disabled={envoi()}
                        onOui={() => void ranger(reste())}
                      />
                    </Show>
                  </>
                }
              >
                <Confirmer nom={tr("Arrêter")} confirme={tr("Arrêter le tournoi")} onOui={() => void faire(() => api.tournoi.arreter(sync.projectId, props.id))} />
              </Show>
            </div>
          </Show>
        </div>
        <Show when={t().etat === "juge"}>
          <p class="tournoi-avis small" role="status">{tr("Le juge compare les travaux…")}</p>
        </Show>
        <Show when={t().avis}>
          {(a) => (
            <p class="tournoi-avis small">
              <strong>{a().coureur ? tr("Le juge garderait {nom}.", { nom: t().coureurs.find((c) => c.id === a().coureur)?.nom }) : tr("Le juge n'a pas choisi.")}</strong> {a().raison}
            </p>
          )}
        </Show>
        <ul class="tournoi-coureurs" aria-label={tr("Les modèles du tournoi")}>
          <For each={t().coureurs.map((c) => c.id)}>
            {(id) => {
              const c = createMemo<Coureur>((avant) => tournoi()?.coureurs.find((x) => x.id === id) ?? avant!);
              return <Fiche c={c()} />;
            }}
          </For>
        </ul>
      </>
    );
  };

  const Difference = () => (
    <Show when={vu()}>
      {(v) => (
        <div class="tournoi-difference">
          <div class="tournoi-entete">
            <button class="petit" onClick={() => setVu(null)}>
              <Icone nom="retour" taille={14} />
              {tr("Tous les modèles")}
            </button>
            <span class="small">
              <strong>{tournoi()?.coureurs.find((c) => c.id === v().coureur)?.nom}</strong> <span class="mono">{v().fichier.chemin}</span>
            </span>
          </div>
          {/* Le même fichier chez les autres, à un geste. */}
          <div class="tournoi-gestes" role="group" aria-label={tr("Le même fichier chez")}>
            <For each={tournoi()?.coureurs.filter((c) => copieDe(c)?.fichiers.some((f) => f.chemin === v().fichier.chemin))}>
              {(c) => (
                <button
                  class="petit"
                  aria-pressed={c.id === v().coureur}
                  onClick={() => void montrer(c, copieDe(c)!.fichiers.find((f) => f.chemin === v().fichier.chemin)!)}
                >
                  {c.nom}
                </button>
              )}
            </For>
          </div>
          <Show when={v().paire} fallback={<p class="code-attente">{tr("Chargement…")}</p>}>
            {(paire) => (
              <Show when={paire().garde} fallback={<p class="code-attente">{tr("Ce fichier ne se montre pas : il est trop gros, ou ce n'est pas du texte.")}</p>}>
                <CodeDiff
                  chemin={v().fichier.chemin}
                  avant={paire().avant ?? ""}
                  apres={paire().apres ?? ""}
                  origine={`tournoi ${v().coureur}`}
                  choix={null}
                  onChoix={() => {}}
                />
              </Show>
            )}
          </Show>
        </div>
      )}
    </Show>
  );

  return (
    <>
      {props.entete(
        <ActionsCarte
          onReglages={props.onReglages}
          agrandie={props.agrandie}
          onAgrandir={props.onAgrandir}
          onPleinEcran={props.onPleinEcran}
          onSupprimer={props.onSupprimer}
          repliees={props.repliees}
        />,
      )}
      <div
        class="carte-corps code tournoi"
        // Comme dans une carte ordinaire : la molette fait défiler, Ctrl et la molette zooment le canevas.
        ref={(e) => e.addEventListener("wheel", (w) => !w.ctrlKey && w.stopPropagation(), { passive: true })}
      >
        <Show when={erreur()}>
          {(e) => (
            <p class="code-avis erreur" role="alert">
              <span>{e()}</span>
              <button class="court" onClick={() => setErreur(null)}>{tr("Fermer")}</button>
            </p>
          )}
        </Show>
        <div class="tournoi-page">
          <Switch>
            <Match when={tournoi() && !refait() && vu()}>
              <Difference />
            </Match>
            <Match when={tournoi() && !refait()}>
              <Resultats />
            </Match>
            <Match when={sync.readOnly()}>
              <p class="vide">{tr("Aucun tournoi ici pour l'instant.")}</p>
            </Match>
            <Match when={decouverte.loading || reglages.loading}>
              <p class="code-attente">{tr("Lecture des modèles…")}</p>
            </Match>
            <Match when={actifs().length === 0}>
              <p class="vide">{tr("Aucun harness prêt : active Claude Code, Codex ou un autre dans les réglages.")}</p>
            </Match>
            <Match when={true}>
              <Preparer />
            </Match>
          </Switch>
        </div>
      </div>
    </>
  );
}
