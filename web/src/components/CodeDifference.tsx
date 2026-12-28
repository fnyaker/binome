// Ce qu'une version, un commit ou le travail en cours a changé dans un fichier
// (docs/code.md § 1 et 3). Rejeter un bloc remet son avant sur le disque ; si
// le fichier a changé depuis, seul ce bloc bouge.

import { type JSX, Match, Show, Switch, createEffect, createSignal, on, onCleanup, onMount } from "solid-js";

import { type Auteur, type Paire, concerne, depuisEditeur, dossierDe, langueDe, nomDe, versEditeur } from "../code";
import { enregistrer, introuvable } from "../codeApi";
import { blocs, fusionner, lignes, rejeter, resoudre } from "../differences";
import type { Plage } from "../liaisonCode";
import { type Avis, revusDe } from "../revus";
import CodeDiff from "./CodeDiff";
import CodeLignes from "./CodeLignes";
import type { ContexteEdition } from "./CodeVue";
import Icone from "./Icone";
import { tr } from "../langues/langue";

export interface SourceDiff {
  /** Ce qui la distingue : `v12`, `git`, `c<commit>`. */
  cle: string;
  /** « Assistant, 14:32 », « Depuis le dernier commit ». */
  titre: string;
  lire: () => Promise<Paire>;
  /** Le disque à présent en fait partie : elle se relit quand il change. */
  vivante?: boolean;
  /** Chaque bloc se garde ou se rejette. */
  parBloc?: boolean;
  /** Remet le fichier entier dans son état d'avant ; absent : rien à remettre. */
  remettre?: { libelle: string; agir: () => Promise<void> };
  /** Fait entrer ce fichier dans le projet (docs/copies.md). */
  reprendre?: () => Promise<void>;
  /** De qui vient l'après, s'il n'est pas dans le projet : à lui les commentaires. */
  auteur?: Auteur;
  /** Elle se relit quand ceci change. */
  version?: () => unknown;
  /** Elle montre un autre dépôt : le fichier du projet n'est pas celui-là. */
  ailleurs?: boolean;
  /** Ce qui se montre sous une ligne (`CodeDiff`). */
  sous?: (a: number | null, b: number | null) => JSX.Element;
  /** Ce qui se fait des lignes choisies, à la place de les commenter à un agent. */
  pied?: (p: { choix: () => Plage | null; texte: () => string; fermer: () => void }) => JSX.Element;
}

const DEPASSE = tr("Ces lignes ont encore changé depuis. Ouvre le fichier pour les reprendre à la main.");

export default function CodeDifference(props: { ctx: ContexteEdition; chemin: string; source: SourceDiff }) {
  const { ctx, chemin, source } = props;
  const [paire, setPaire] = createSignal<Paire | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  const [choix, setChoix] = createSignal<Plage | null>(null);
  const revus = revusDe(ctx.sync.projectId);
  let demande = 0;
  const lire = async () => {
    const n = ++demande;
    setErreur(null);
    try {
      const p = await source.lire();
      if (n === demande) setPaire(p);
    } catch (e) {
      if (n === demande) setErreur((e as Error).message);
    }
  };
  onMount(lire);
  // Qui a changé ce fichier en dernier : à lui les commentaires.
  onMount(() => !source.ailleurs && !ctx.disque(chemin) && void ctx.relire(chemin).catch(() => {}));
  createEffect(on(paire, () => setChoix(null)));
  createEffect(on(() => source.version?.(), lire, { defer: true }));
  onCleanup(ctx.sync.surCode((e) => source.vivante && (e.git || e.copies || concerne(e, chemin)) && void lire()));

  /** Il y a un avant et un après : chaque bloc se décide. */
  const parBloc = () => !!source.parBloc && !ctx.seule() && paire()?.avant != null && paire()?.apres != null;
  const faire = async (f: () => Promise<void>) => {
    setOccupe(true);
    try {
      await f();
    } catch (e) {
      ctx.echouer(e);
    }
    setOccupe(false);
  };
  const decider = (bloc: number, empreinte: string, avis: Avis | null, empreintes: string[]) => {
    const defait = avis === null && revus.lire(empreinte) === "rejete";
    if (avis !== "rejete" && !defait) return revus.noter(empreinte, avis);
    void faire(async () => {
      const [avant, apres] = [versEditeur(paire()!.avant!), versEditeur(paire()!.apres!)];
      const l = blocs(lignes(avant), lignes(apres));
      const rejetes = empreintes.flatMap((e, i) => (revus.lire(e) === "rejete" ? [i] : []));
      const connu = rejeter(avant, apres, l, rejetes);
      const voulu = rejeter(avant, apres, l, defait ? rejetes.filter((i) => i !== bloc) : [...rejetes, bloc]);
      const disque = await ctx.relire(chemin).catch((e) => {
        throw introuvable(e) ? new Error(tr("Ce fichier n'est plus sur le disque. « Remettre » le ramène en entier.")) : e;
      });
      const base = { texte: disque.texte ?? "", empreinte: disque.empreinte };
      const texte = resoudre(fusionner(connu, voulu, versEditeur(base.texte)), []);
      if (texte === null) throw new Error(DEPASSE);
      ctx.aMoi(chemin);
      const r = await enregistrer(ctx.api, chemin, depuisEditeur(texte, base.texte), base);
      if ("conflit" in r) throw new Error(DEPASSE);
      ctx.poserDisque(r.fichier);
      // Une différence vivante perd le bloc d'elle-même ; il ne resterait qu'une
      // décision qui s'appliquerait au même changement s'il revenait.
      if (source.vivante) await lire();
      else revus.noter(empreinte, avis);
    });
  };

  return (
    <>
      <TeteContenu ctx={ctx} chemin={chemin} detail={source.titre}>
        <Show when={source.remettre && !ctx.seule() && source.remettre}>
          {(r) => (
            <button
              class="court"
              title={tr("Remet tout le fichier comme il était avant")}
              disabled={occupe() || !paire()}
              onClick={() => faire(async () => (await r().agir(), await lire()))}
            >
              <Icone nom="annuler" taille={14} />
              {r().libelle}
            </button>
          )}
        </Show>
        <Show when={!ctx.seule() && source.reprendre}>
          {(r) => (
            <button
              class="court primary"
              title={tr("Fait entrer ce fichier dans le projet")}
              disabled={occupe() || !paire() || paire()!.avant === paire()!.apres}
              onClick={() => faire(async () => (await r()(), await lire()))}
            >{tr("Reprendre ce fichier")}</button>
          )}
        </Show>
        {/* Un fichier qui n'est que dans une copie ne s'ouvre pas dans le projet. */}
        <Show when={!source.ailleurs && (!source.auteur || paire()?.avant != null)}>
          <button class="court" onClick={() => ctx.ouvrirFichier(chemin)}>
            {ctx.habit ? tr("Fermer") : tr("Ouvrir")}
          </button>
        </Show>
      </TeteContenu>
      <Show
        when={paire()}
        fallback={
          <Show when={erreur()} fallback={<p class="code-attente">{tr("Chargement…")}</p>}>
            <Echec texte={erreur()!} onReessayer={lire} />
          </Show>
        }
      >
        {(p) => (
          <Switch
            fallback={
              <>
                <Show when={p().avant === null || p().apres === null}>
                  <p class="code-note small">{p().avant === null ? tr("Fichier créé.") : tr("Fichier supprimé.")}</p>
                </Show>
                <CodeDiff
                  chemin={chemin}
                  avant={p().avant ?? ""}
                  apres={p().apres ?? ""}
                  origine={source.cle}
                  avis={parBloc() ? revus.lire : undefined}
                  onAvis={parBloc() ? decider : undefined}
                  occupe={occupe()}
                  choix={choix()}
                  onChoix={setChoix}
                  sous={source.sous}
                />
                <Show when={p().apres !== null}>
                  <Show
                    when={source.pied}
                    fallback={
                      <CodeLignes
                        ctx={ctx}
                        chemin={chemin}
                        texte={versEditeur(p().apres!)}
                        choix={choix()}
                        dernier={source.auteur ?? ctx.disque(chemin)?.dernier ?? null}
                      />
                    }
                  >
                    {(pied) => pied()({ choix, texte: () => versEditeur(p().apres!), fermer: () => setChoix(null) })}
                  </Show>
                </Show>
              </>
            }
          >
            <Match when={!p().garde || (p().avant === null && p().apres === null)}>
              <div class="code-rien">
                <Icone nom="document" taille={22} />
                <p>{tr("Ce changement est noté, mais pas son contenu : le fichier est trop gros, ou ce n'est pas du texte.")}</p>
              </div>
            </Match>
          </Switch>
        )}
      </Show>
    </>
  );
}

/** Le haut d'un contenu : revenir (carte étroite), le nom, ce qu'on peut faire. */
export function TeteContenu(props: { ctx: ContexteEdition; chemin: string; detail?: JSX.Element; children: JSX.Element }) {
  const Habit = props.ctx.habit?.tete;
  if (Habit) return <Habit detail={props.detail}>{props.children}</Habit>;
  return (
    <header class="code-tete">
      <Show when={props.ctx.etroit()}>
        <button class="icon" aria-label={tr("Fermer le fichier")} title={tr("Fermer le fichier")} onClick={() => props.ctx.fermerContenu()}>
          <Icone nom="retour" taille={16} />
        </button>
      </Show>
      <span class="code-titre" title={props.chemin} data-langue={langueDe(props.chemin)}>
        <strong>{nomDe(props.chemin)}</strong>
        <Show when={props.detail} fallback={<span class="muted small">{dossierDe(props.chemin)}</span>}>
          <span class="muted small">{props.detail}</span>
        </Show>
      </span>
      <span class="code-tete-gestes">{props.children}</span>
    </header>
  );
}

export function Echec(props: { texte: string; onReessayer: () => void }) {
  return (
    <div class="code-erreur" role="alert">
      <p class="small">{props.texte}</p>
      <button class="court" onClick={props.onReessayer}>{tr("Réessayer")}</button>
    </div>
  );
}
