// L'onglet « GitHub » de la carte Code (docs/code.md § 7) : relier GitHub, les
// demandes de fusion du dépôt, en ouvrir une. Rien ne se lit avant qu'on ouvre
// l'onglet.

import { For, Match, Show, Switch, createEffect, createMemo, createSignal, on, onCleanup, onMount } from "solid-js";
import { createStore, reconcile } from "solid-js/store";
import { Portal } from "solid-js/web";

import { champGarde } from "../brouillons";
import { type EtatGit, pousserPossible } from "../code";
import { aRelier } from "../codeApi";
import { type Demande, type Detail, type EtatGithub, type Relecture, adresseJeton, delai, lireRelecture } from "../github";
import { type DepotGithub, githubApi } from "../githubApi";
import { ilYA } from "../quand";
import CodeDemande from "./CodeDemande";
import { Echec } from "./CodeDifference";
import type { ContexteCode } from "./CodeVue";
import Icone from "./Icone";
import Modal from "./Modal";
import { fragments, tr, trn } from "../langues/langue";

/** Ce que la carte sait de GitHub : gardé quand l'onglet se ferme, ou laisse sa
 * place à un fichier sur un écran étroit. */
export function suivreGithub(projet: string) {
  const api = githubApi(projet);
  const [etat, setEtat] = createSignal<EtatGithub | null>(null);
  const [liste, setListe] = createSignal<Demande[] | null>(null);
  const [fermees, voirFermees] = createSignal(false);
  const [garde, garder] = champGarde(`github.${projet}`);
  const numero = () => Number(garde()) || null;
  // Par morceaux : ce qu'on écrit sous une remarque survit à la relecture.
  const [lu, setLu] = createStore<{ detail: Detail | null }>({ detail: null });
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [neuve, setNeuve] = createSignal(false);
  let demande = 0;

  const depot = (): DepotGithub => api.dans(etat()!.depot!);
  const echec = (e: unknown) => {
    // L'accès a été retiré chez GitHub : la carte propose de le relier.
    if (aRelier(e)) setEtat((x) => x && { ...x, relie: false, compte: null });
  };
  const lire = async () => {
    const n = ++demande;
    try {
      const x = etat() ?? (await api.etat());
      if (n !== demande) return;
      setEtat(x);
      if (x.relie && x.depot) {
        const ouverte = numero();
        if (ouverte) {
          const d = await depot().detail(ouverte);
          if (n === demande) setLu("detail", reconcile(d));
        } else {
          const l = await depot().demandes(fermees());
          if (n === demande) setListe(l);
        }
      }
      if (n === demande) setErreur(null);
    } catch (e) {
      if (n !== demande) return;
      echec(e);
      setErreur(aRelier(e) ? null : (e as Error).message);
    }
  };
  /** Relit aussi le dépôt et l'accès. */
  const toutRelire = () => {
    demande++;
    setEtat(null);
    return lire();
  };
  const ouvrir = (n: number | null) => {
    garder(n ? String(n) : "");
    setLu("detail", null);
    setNeuve(false);
    setErreur(null);
    return lire();
  };
  const relecture = createMemo(() => {
    const [brut, poser] = champGarde(`relecture.${projet}.${numero()}`);
    const lue = createMemo(() => lireRelecture(brut()));
    return { lue, poser: (r: Relecture | null) => poser(r ? JSON.stringify(r) : "") };
  });
  return {
    api,
    etat,
    depot,
    liste,
    fermees,
    voirFermees: (oui: boolean) => (setListe(null), voirFermees(oui), lire()),
    numero,
    detail: () => (lu.detail?.numero === numero() ? lu.detail : null),
    erreur,
    echec,
    lire,
    toutRelire,
    ouvrir,
    neuve,
    setNeuve,
    /** Les remarques écrites et pas encore envoyées. */
    relecture: () => relecture().lue(),
    poserRelecture: (r: Relecture | null) => relecture().poser(r),
    /** Les fichiers déjà ouverts, par version : `commit chemin`. */
    vus: createSignal<ReadonlySet<string>>(new Set()),
    /** Où l'on en était de la demande : étroite, la carte la cache pour un fichier. */
    defilement: { numero: 0, haut: 0 },
  };
}
export type SuiviGithub = ReturnType<typeof suivreGithub>;

export default function CodeGithub(props: { ctx: ContexteCode }) {
  const { ctx } = props;
  const g = ctx.github;
  const [git, setGit] = createSignal<EtatGit | null>(ctx.dernierGit.lire());
  const lireGit = async () => {
    const x = await ctx.api.git().catch(() => null);
    if (!x) return;
    ctx.dernierGit.poser(x);
    setGit(x);
  };
  onMount(() => (void g.lire(), void lireGit()));

  // Une lecture après l'autre, plus vite quand des tests tournent ; rien tant
  // que la page est cachée.
  let minuteur: ReturnType<typeof setTimeout> | undefined;
  const bientot = (ms: number) => {
    clearTimeout(minuteur);
    minuteur = setTimeout(async () => {
      if (document.visibilityState === "visible" && g.etat()?.relie) await g.lire();
      bientot(delai(g.detail()));
    }, ms);
  };
  createEffect(on(() => delai(g.detail()), bientot));
  const revenu = () => document.visibilityState === "visible" && bientot(0);
  document.addEventListener("visibilitychange", revenu);
  onCleanup(() => (clearTimeout(minuteur), document.removeEventListener("visibilitychange", revenu)));
  // Un agent vient de pousser, ou l'humain de changer de branche.
  onCleanup(ctx.sync.surCode((e) => e.git && (void lireGit(), bientot(1500))));

  let cadre!: HTMLDivElement;
  createEffect(
    on(
      () => g.detail()?.numero,
      (n) => {
        if (n && n === g.defilement.numero) queueMicrotask(() => (cadre.scrollTop = g.defilement.haut));
        else if (n) g.defilement = { numero: n, haut: (cadre.scrollTop = 0) };
      },
    ),
  );

  return (
    <div
      class="code-liste code-github"
      ref={cadre}
      onScroll={() => g.detail() && (g.defilement = { numero: g.detail()!.numero, haut: cadre.scrollTop })}
    >
      <Show when={g.erreur()}>{(e) => <Echec texte={e()} onReessayer={g.toutRelire} />}</Show>
      <Switch fallback={<Show when={!g.erreur()}>{<p class="code-attente">{tr("Chargement…")}</p>}</Show>}>
        <Match when={g.etat() && !g.etat()!.depot}>
          <div class="code-vide vide">
            <p>{tr("Ce projet n'est pas encore sur GitHub.")}</p>
            <p class="small muted">{tr("Pousse-le vers un dépôt de GitHub depuis l'onglet Git : ses demandes de fusion se liront et se fusionneront ici.")}</p>
            <button class="primary" onClick={() => ctx.aller("git")}>{tr("Aller à l'onglet Git")}</button>
            <button onClick={g.toutRelire}>{tr("C'est fait, revérifier")}</button>
          </div>
        </Match>
        <Match when={g.etat() && !g.etat()!.relie}>
          <Relier g={g} />
        </Match>
        <Match when={g.numero()}>
          <Show when={g.detail()} fallback={<Attente g={g} />}>
            <CodeDemande ctx={ctx} d={g.detail()!} git={git()} />
          </Show>
        </Match>
        <Match when={g.neuve()}>
          <Neuve ctx={ctx} git={git()} />
        </Match>
        <Match when={g.liste()}>{(l) => <Liste ctx={ctx} l={l()} git={git()} />}</Match>
      </Switch>
    </div>
  );
}

/** La demande gardée n'a pas pu se lire : elle n'enferme pas. */
function Attente(props: { g: SuiviGithub }) {
  return (
    <>
      <div class="gh-retour">
        <button class="court" onClick={() => props.g.ouvrir(null)}>
          <Icone nom="retour" taille={14} />
          {tr("Toutes les demandes")}
        </button>
      </div>
      <Show when={!props.g.erreur()}>
        <p class="code-attente">{tr("Lecture de la demande…")}</p>
      </Show>
    </>
  );
}

function Relier(props: { g: SuiviGithub }) {
  const { g } = props;
  const [jeton, setJeton] = createSignal("");
  const [coller, setColler] = createSignal(false);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  const relier = async (j?: string) => {
    if (occupe()) return;
    setOccupe(true);
    setErreur(null);
    try {
      await g.api.relier(j);
      await g.toutRelire();
    } catch (e) {
      setErreur((e as Error).message);
      if (!j) setColler(true);
    }
    setOccupe(false);
  };
  return (
    <div class="code-vide vide gh-relier">
      <p>{tr("Relie GitHub pour ouvrir, relire et fusionner les demandes sans quitter Binome.")}</p>
      <p class="small muted">{tr("Une seule fois pour tous tes projets. L'accès reste dans le coffre de Binome : les agents ne le voient pas.")}</p>
      <button class="primary" disabled={occupe()} title={tr("Reprend l'accès de GitHub CLI (gh) ou de Git")} onClick={() => relier()}>
        {occupe() && !coller() ? tr("Connexion…") : tr("Relier avec l'accès de ce PC")}
      </button>
      <Show when={erreur()}>
        {(e) => (
          <p class="error small" role="alert">
            {e()}
          </p>
        )}
      </Show>
      <Show
        when={coller()}
        fallback={
          <button class="petit" onClick={() => setColler(true)}>{tr("Coller un jeton à la place")}</button>
        }
      >
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void relier(jeton());
          }}
        >
          <p class="small">
            {fragments(tr("<a>Crée un jeton sur GitHub</a> : les droits utiles y sont déjà cochés. Choisis tes dépôts, puis colle-le ici.")).map((f) =>
              f.balise ? (
                <a href={adresseJeton(g.etat()?.depot?.proprietaire)} target="_blank" rel="noopener noreferrer">
                  {f.texte}
                </a>
              ) : (
                f.texte
              ),
            )}
          </p>
          <input
            type="password"
            aria-label={tr("Jeton de GitHub")}
            placeholder={tr("github_pat_…")}
            autocomplete="off"
            value={jeton()}
            onInput={(e) => setJeton(e.currentTarget.value)}
          />
          <button class="court primary" type="submit" disabled={!jeton().trim() || occupe()}>
            {occupe() ? tr("Connexion…") : tr("Relier")}
          </button>
        </form>
      </Show>
    </div>
  );
}

const ETATS: Record<Demande["etat"], string> = { ouverte: tr("Ouverte"), fermee: tr("Fermée"), fusionnee: tr("Fusionnée") };
export function EtatDemande(props: { d: Demande }) {
  const mot = () => (props.d.etat === "ouverte" && props.d.brouillon ? tr("Brouillon") : ETATS[props.d.etat]);
  return (
    <span class="code-mention gh-etat" data-etat={mot()}>
      {mot()}
    </span>
  );
}

function Liste(props: { ctx: ContexteCode; l: Demande[]; git: EtatGit | null }) {
  const { ctx } = props;
  const g = ctx.github;
  const [delier, setDelier] = createSignal(false);
  const ici = (d: Demande) => !d.ailleurs && d.etat === "ouverte" && d.de === props.git?.branche;
  return (
    <>
      <div class="gh-tete">
        <span class="segments" role="group" aria-label={tr("Quelles demandes")}>
          <For each={[false, true]}>
            {(x) => (
              <button class="court" aria-pressed={g.fermees() === x} onClick={() => g.fermees() !== x && g.voirFermees(x)}>
                {x ? tr("Fermées") : tr("Ouvertes")}
              </button>
            )}
          </For>
        </span>
        <Show when={!ctx.seule() && !props.l.some(ici)}>
          <button class="court primary" onClick={() => g.setNeuve(true)}>
            <Icone nom="plus" taille={14} />
            {tr("Ouvrir une demande")}
          </button>
        </Show>
      </div>
      <For
        each={props.l}
        fallback={
          <div class="code-vide vide">
            <p>{g.fermees() ? tr("Aucune demande fermée.") : tr("Aucune demande ouverte.")}</p>
            <Show when={!g.fermees()}>
              <p class="small muted">{tr("Une demande fait relire et tester le travail d'une branche avant qu'il rejoigne la principale. Commite sur une branche dans l'onglet Git, puis ouvre-la ici.")}</p>
            </Show>
          </div>
        }
      >
        {(d) => (
          <button class="code-ligne haute" onClick={() => g.ouvrir(d.numero)}>
            <span class="code-auteur">{d.titre}</span>
            <Show when={!ici(d)} fallback={<span class="code-mention gh-ici">{tr("Ta branche")}</span>}>
              <EtatDemande d={d} />
            </Show>
            <span class="code-version-quoi small">
              <span class="code-nom">
                #{d.numero} · {d.auteur} · {ilYA(d.quand, Date.now())}
              </span>
            </span>
          </button>
        )}
      </For>
      <p class="gh-compte small muted">
        <span>
          {g.etat()!.depot!.proprietaire}/{g.etat()!.depot!.nom}
          <Show when={g.etat()!.compte}>{tr(", relié avec {compte}", { compte: g.etat()!.compte })}</Show>
        </span>
        <button class="petit" onClick={() => setDelier(true)}>{tr("Délier")}</button>
      </p>
      <Show when={delier()}>
        <Portal>
          <Modal
            title={tr("Délier GitHub ?")}
            onClose={() => setDelier(false)}
            pied={
              <>
                <button autofocus onClick={() => setDelier(false)}>{tr("Annuler")}</button>
                <button
                  class="danger"
                  onClick={() => {
                    setDelier(false);
                    void g.api.delier().then(g.toutRelire, ctx.echouer);
                  }}
                >{tr("Délier")}</button>
              </>
            }
          >
            <p class="doc-suppression">{tr("Binome oublie cet accès, pour tous tes projets. Rien ne change sur GitHub ; il se relie à nouveau d'un clic, ou avec un jeton.")}</p>
          </Modal>
        </Portal>
      </Show>
    </>
  );
}

/** Ouvrir une demande depuis la branche du projet : elle est poussée au besoin. */
function Neuve(props: { ctx: ContexteCode; git: EtatGit | null }) {
  const { ctx } = props;
  const g = ctx.github;
  const projet = ctx.sync.projectId;
  const branche = () => props.git?.branche ?? "";
  const [titre, setTitre] = champGarde(`demande.titre.${projet}`);
  const [corps, setCorps] = champGarde(`demande.corps.${projet}`);
  const [bases, setBases] = createSignal<string[] | null>(null);
  const [vers, setVers] = createSignal("");
  const [brouillon, setBrouillon] = createSignal(false);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  onMount(() => {
    if (!titre()) setTitre(props.git?.commits[0]?.titre ?? "");
    g.depot()
      .bases()
      .then(
        (l) => (setBases(l), setVers(l[0] ?? "")),
        (e) => (g.echec(e), setErreur((e as Error).message)),
      );
  });
  const surPlace = () => !!bases() && branche() === vers();
  const pousse = () => !!props.git && pousserPossible(props.git);
  const dehors = () => props.git?.fichiers.length ?? 0;
  const ouvrir = async () => {
    if (occupe() || !titre().trim()) return;
    setOccupe(true);
    setErreur(null);
    try {
      if (pousse()) ctx.dernierGit.poser(await ctx.api.pousser());
      const d = await g.depot().ouvrir({ titre: titre(), corps: corps(), de: branche(), vers: vers(), brouillon: brouillon() });
      setTitre("");
      setCorps("");
      ctx.dire(tr("La demande {numero} est ouverte.", { numero: d.numero }));
      await g.ouvrir(d.numero);
    } catch (e) {
      g.echec(e);
      setErreur((e as Error).message);
    }
    setOccupe(false);
  };
  return (
    <form
      class="gh-neuve"
      onSubmit={(e) => {
        e.preventDefault();
        void ouvrir();
      }}
    >
      <h4 class="gh-titre">{tr("Ouvrir une demande de fusion")}</h4>
      <Show when={bases()} fallback={<Show when={!erreur()}>{<p class="muted">{tr("Lecture des branches…")}</p>}</Show>}>
        {(l) => (
          <>
            <p class="gh-trajet mono">
              <span>{branche() || tr("(aucune branche)")}</span>
              <Icone nom="avancer" taille={14} />
              {/* Pas `Choix` : il met une majuscule, qu'un nom de branche n'a pas. */}
              <select class="mono" aria-label={tr("Branche qui reçoit")} onChange={(e) => setVers(e.currentTarget.value)}>
                <For each={l()}>
                  {(b) => (
                    <option value={b} selected={b === vers()}>
                      {b}
                    </option>
                  )}
                </For>
              </select>
            </p>
            <Show
              when={branche() && !surPlace()}
              fallback={
                <>
                  <p class="small">{tr("Le projet est sur « {branche} », la branche qui recevrait la demande. Dans l'onglet Git, crée une branche et commite ton travail dessus, puis reviens.", { branche: branche() })}</p>
                  <button type="button" class="primary" onClick={() => ctx.aller("git")}>{tr("Aller à l'onglet Git")}</button>
                </>
              }
            >
              <label>
                <span class="small">{tr("Titre")}</span>
                <input required value={titre()} onInput={(e) => setTitre(e.currentTarget.value)} />
              </label>
              <label>
                <span class="small">{tr("Ce qu'elle change, et pourquoi (facultatif)")}</span>
                <textarea rows={4} value={corps()} onInput={(e) => setCorps(e.currentTarget.value)} />
              </label>
              <label class="git-portee small">
                <input type="checkbox" checked={brouillon()} onChange={(e) => setBrouillon(e.currentTarget.checked)} />
                {tr("Brouillon : pas encore prête à être relue")}
              </label>
              <Show when={dehors() > 0}>
                <p class="small gh-attention">
                  {trn(dehors(), "{n} fichier changé et pas commité ne partira pas.", "{n} fichiers changés et pas commités ne partiront pas.")}
                </p>
              </Show>
              <button class="primary" type="submit" disabled={occupe() || !titre().trim()}>
                {occupe() ? tr("Ouverture…") : pousse() ? tr("Pousser et ouvrir la demande") : tr("Ouvrir la demande")}
              </button>
            </Show>
          </>
        )}
      </Show>
      <Show when={erreur()}>
        {(e) => (
          <p class="error small" role="alert">
            {e()}
          </p>
        )}
      </Show>
      <button type="button" disabled={occupe()} onClick={() => g.setNeuve(false)}>{tr("Annuler")}</button>
    </form>
  );
}
