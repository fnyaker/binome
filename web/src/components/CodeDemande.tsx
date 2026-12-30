// Une demande de fusion (docs/code.md § 7) : où en est la fusion, les tests, les
// fichiers à relire, les remarques, ce qu'on en dit, et la faire corriger.

import { For, type JSX, Show, createSignal, onMount } from "solid-js";
import { Portal } from "solid-js/web";

import { champGarde } from "../brouillons";
import { type ContextItem, FIL } from "../chat";
import { type EtatGit, citer, compteLignes, nomDe } from "../code";
import {
  type Detail,
  type Fil,
  type FichierDemande,
  METHODES,
  type Methode,
  type Mot,
  type Remarque,
  type Test,
  aCorriger,
  avecRemarque,
  bilanACorriger,
  bilanTests,
  commentable,
  demandeCorrection,
  filsSous,
  fusionDe,
  ouDe,
  sansRemarque,
  trierTests,
  visible,
} from "../github";
import type { Verdict } from "../githubApi";
import { type Plage, liaisonDe } from "../liaisonCode";
import { ilYA } from "../quand";
import { Choix } from "./Champs";
import { Genre } from "./CodeChangements";
import { Bilan } from "./CodeDiff";
import type { SourceDiff } from "./CodeDifference";
import { Nom } from "./CodeFichiers";
import { EtatDemande } from "./CodeGithub";
import type { ContexteCode } from "./CodeVue";
import Icone, { type NomIcone } from "./Icone";
import Markdown from "./Markdown";
import Modal from "./Modal";
import { tr, trn } from "../langues/langue";

/** Les journaux joints à une correction : la fin de chacun, pour les premiers tests. */
const JOURNAUX = 3;
const JOURNAL_MAX = 4000;

type Faire = (f: () => Promise<unknown>, dit?: string, geste?: { libelle: string; agir: () => void }) => Promise<boolean>;

export default function CodeDemande(props: { ctx: ContexteCode; d: Detail; git: EtatGit | null }) {
  const { ctx } = props;
  const g = ctx.github;
  const n = props.d.numero;
  const [occupe, setOccupe] = createSignal(false);
  const faire: Faire = async (f, dit, geste) => {
    if (occupe()) return false;
    setOccupe(true);
    try {
      await f();
      if (dit) ctx.dire(dit, geste);
      await g.lire();
      return true;
    } catch (e) {
      g.echec(e);
      ctx.echouer(e);
      return false;
    } finally {
      setOccupe(false);
    }
  };
  const ouverte = () => props.d.etat === "ouverte";
  const agir = () => !ctx.seule() && ouverte();

  // ---- Les fichiers ---------------------------------------------------------------

  /** Des remarques attendent : les fichiers restent tels que l'humain les a lus. */
  const lus = () => g.relecture() ?? { tete: props.d.tete, base: props.d.base };
  const [vus, setVus] = g.vus;
  const cleVu = (f: FichierDemande) => `${lus().tete} ${f.chemin}`;
  const source = (f: FichierDemande): SourceDiff => ({
    cle: `demande ${n}`,
    titre: tr("Demande #{n}", { n }),
    lire: () => g.depot().paire(n, f, lus().base, lus().tete),
    version: () => lus().tete,
    ailleurs: true,
    sous: (a, b) => <SousLigne ctx={ctx} chemin={f.chemin} a={a} b={b} faire={faire} />,
    pied: (p) => <PiedRelecture ctx={ctx} f={f} {...p} onSuivant={suivantDe(f)} />,
  });
  const montrer = (f: FichierDemande) => {
    setVus((v) => new Set([...v, cleVu(f)]));
    ctx.ouvrirDiff(f.chemin, source(f));
  };
  const suivantDe = (f: FichierDemande) => () => {
    const l = props.d.fichiers;
    const s = l[l.findIndex((x) => x.chemin === f.chemin) + 1];
    return s && { nom: nomDe(s.chemin), agir: () => montrer(s) };
  };
  const montrerChemin = (chemin: string) => {
    const f = props.d.fichiers.find((x) => x.chemin === chemin);
    if (f) montrer(f);
  };
  const affiche = (chemin: string) => {
    const c = ctx.contenu();
    return c?.t === "diff" && c.source.cle === `demande ${n}` && c.chemin === chemin;
  };
  const combienLus = () => props.d.fichiers.filter((f) => vus().has(cleVu(f))).length;

  // ---- La fusion ------------------------------------------------------------------

  const [aFusionner, setAFusionner] = createSignal(false);
  const passerSur = () => faire(() => g.depot().branche(n, props.d.vers), tr("Le projet est sur « {vers} », à jour.", { vers: props.d.vers }));
  const fusionner = (methode: Methode, effacer: boolean) =>
    faire(async () => {
      const { avis } = await g.depot().fusionner(n, methode, props.d.tete, effacer);
      const geste = ctx.seule() ? undefined : { libelle: tr("Passer sur « {vers} »", { vers: props.d.vers }), agir: () => void passerSur() };
      ctx.dire(tr("La demande {n} est fusionnée dans « {vers} ». {valeur}", { n, vers: props.d.vers, valeur: avis ?? "" }).trim(), geste);
    });
  const fermer = () =>
    faire(() => g.depot().fermer(n, true), tr("La demande {n} est fermée, sans être fusionnée.", { n }), {
      libelle: tr("Annuler||un geste"),
      agir: () => void faire(() => g.depot().fermer(n, false)),
    });

  const fusion = () => fusionDe(props.d);
  const tests = () => bilanTests(props.d.tests);
  /** Ce qui presse : corriger si quelque chose cloche, fusionner sinon. */
  const aCorrigerDAbord = () => fusion().ton === "mal" || fusion().ton === "attention";
  const enCours = () => props.d.fils.filter((f) => !f.regle).length;

  return (
    <>
      <div class="gh-retour">
        <button class="court" onClick={() => g.ouvrir(null)}>
          <Icone nom="retour" taille={14} />
          {tr("Toutes les demandes")}
        </button>
        <a class="gh-lien small" href={props.d.adresse} target="_blank" rel="noopener noreferrer">
          {tr("Sur GitHub")}
          <Icone nom="fleche" taille={13} />
        </a>
      </div>
      <div class="gh-demande-tete">
        <h4 class="gh-titre">{props.d.titre}</h4>
        <EtatDemande d={props.d} />
        <p class="small muted">{tr("#{n}, de {auteur}, {ilYA}", { n, auteur: props.d.auteur, ilYA: ilYA(props.d.quand, Date.now()) })}</p>
        <p class="gh-trajet mono small">
          <span title={props.d.de}>{props.d.de}</span>
          <Icone nom="avancer" taille={13} />
          <span title={props.d.vers}>{props.d.vers}</span>
        </p>
      </div>

      <Show when={ouverte()}>
        <div class="gh-fusion" data-ton={fusion().ton}>
          <p role="status">{fusion().texte}</p>
          <Show when={!ctx.seule()}>
            <Show when={fusion().possible}>
              <button classList={{ primary: !aCorrigerDAbord() }} disabled={occupe()} onClick={() => setAFusionner(true)}>
                <Icone nom="reunion" taille={15} />
                {tr("Fusionner")}
              </button>
            </Show>
            <Show when={fusion().suite === "prete"}>
              <button
                class="primary"
                disabled={occupe()}
                onClick={() => faire(() => g.depot().prete(n), tr("La demande est prête à être relue et fusionnée."))}
              >{tr("Dire qu'elle est prête")}</button>
            </Show>
            <Show when={fusion().suite === "miseAJour"}>
              <button
                class="primary"
                disabled={occupe()}
                onClick={() => faire(() => g.depot().mettreAJour(n, props.d.tete), tr("« {de} » reçoit ce que « {vers} » a de neuf.", { de: props.d.de, vers: props.d.vers }))}
              >{tr("Mettre à jour la branche")}</button>
            </Show>
          </Show>
        </div>
      </Show>

      <Show when={agir()}>
        <Correction ctx={ctx} d={props.d} git={props.git} faire={faire} occupe={occupe()} dAbord={aCorrigerDAbord()} />
      </Show>

      <Show when={visible(props.d.corps)}>
        {(t) => (
          <Section titre={tr("Description")} ouverte>
            <div class="gh-texte">
              <Markdown text={t()} />
            </div>
          </Section>
        )}
      </Show>

      <Section titre={tr("Tests")} note={tests().texte} ton={tests().ton} ouverte={tests().ton !== "bien"}>
        <Show when={props.d.testsCaches}>
          {(p) => <p class="gh-note small">{tr("Les tests de GitHub ne se lisent pas : {p}", { p: p() })}</p>}
        </Show>
        <For each={trierTests(props.d.tests)} fallback={<p class="gh-note small">{tr("Rien ne teste ce dépôt pour l'instant.")}</p>}>
          {(t) => <UnTest ctx={ctx} t={t} />}
        </For>
      </Section>

      <Section
        titre={trn(props.d.fichiersEnTout, "{n} fichier", "{n} fichiers")}
        note={combienLus() > 0 ? tr("{combienLus} sur {length} ouverts", { combienLus: combienLus(), length: props.d.fichiers.length }) : undefined}
        bilan={<Bilan plus={props.d.plus} moins={props.d.moins} />}
        ouverte
      >
        <For each={props.d.fichiers}>
          {(f) => (
            <button
              class="code-ligne sous"
              classList={{ actif: affiche(f.chemin), lue: vus().has(cleVu(f)) }}
              title={f.de ? tr("{de} devenu {chemin}", { de: f.de, chemin: f.chemin }) : f.chemin}
              onClick={() => montrer(f)}
            >
              <Genre genre={f.genre} />
              <Nom chemin={f.chemin} />
              <Bilan plus={f.plus} moins={f.moins} />
              <Show when={vus().has(cleVu(f))}>
                <span class="gh-lu" role="img" aria-label={tr("Déjà ouvert")}>
                  <Icone nom="coche" taille={13} />
                </span>
              </Show>
            </button>
          )}
        </For>
        <Show when={props.d.fichiersEnTout > props.d.fichiers.length}>
          <p class="gh-note small">{tr("Les autres se relisent sur GitHub.")}</p>
        </Show>
      </Section>

      <Show when={props.d.fils.length > 0}>
        <Section titre={tr("Remarques sur des lignes")} note={enCours() > 0 ? tr("{enCours} à traiter", { enCours: enCours() }) : tr("Toutes réglées")} ouverte={enCours() > 0}>
          <For each={props.d.fils}>
            {(f) => <UnFil ctx={ctx} f={f} faire={faire} onAller={() => montrerChemin(f.chemin)} />}
          </For>
        </Section>
      </Show>

      <Show when={props.d.conversation.length > 0}>
        <Section titre={tr("Conversation")} note={String(props.d.conversation.length)} ouverte>
          <For each={props.d.conversation}>{(m) => <UnMot m={m} />}</For>
          <Show when={props.d.tronque}>
            <p class="gh-note small">{tr("Les plus récentes sont sur GitHub.")}</p>
          </Show>
        </Section>
      </Show>

      <Show when={!ctx.seule()}>
        <TaRelecture ctx={ctx} d={props.d} faire={faire} occupe={occupe()} onAller={montrerChemin} />
        <div class="gh-fin">
          <Show when={props.d.etat !== "fusionnee"}>
            <button
              class="court"
              disabled={occupe()}
              onClick={() => (ouverte() ? fermer() : faire(() => g.depot().fermer(n, false), tr("La demande {n} est rouverte.", { n })))}
            >
              {ouverte() ? tr("Fermer sans fusionner") : tr("Rouvrir la demande")}
            </button>
          </Show>
        </div>
      </Show>
      <Show when={aFusionner()}>
        <Portal>
          <Fusionner
            d={props.d}
            onFermer={() => setAFusionner(false)}
            onFusionner={(m, e) => (setAFusionner(false), void fusionner(m, e))}
          />
        </Portal>
      </Show>
    </>
  );
}

function Section(props: { titre: string; note?: string; ton?: string; bilan?: JSX.Element; ouverte?: boolean; children: JSX.Element }) {
  const [ouverte, setOuverte] = createSignal<boolean | null>(null);
  // Tant que l'humain n'y touche pas, elle s'ouvre quand il y a à voir.
  const vue = () => ouverte() ?? !!props.ouverte;
  return (
    <section class="gh-section">
      <button class="gh-section-tete" aria-expanded={vue()} onClick={() => setOuverte(!vue())}>
        <span class="code-chevron" classList={{ ouvert: vue() }}>
          <Icone nom="chevron" taille={13} />
        </span>
        <strong>{props.titre}</strong>
        <Show when={props.note}>
          <span class="gh-ton small" data-ton={props.ton}>
            {props.note}
          </span>
        </Show>
        {props.bilan}
      </button>
      <Show when={vue()}>{props.children}</Show>
    </section>
  );
}

const ISSUES: Record<Test["issue"], { icone: NomIcone; mot: string }> = {
  echoue: { icone: "fermer", mot: tr("En échec") },
  attente: { icone: "historique", mot: tr("En cours") },
  reussi: { icone: "coche", mot: tr("Réussi") },
  ignore: { icone: "moins", mot: tr("Pas lancé") },
};

function UnTest(props: { ctx: ContexteCode; t: Test }) {
  const { ctx } = props;
  const interieur = () => (
    <>
      <span class="gh-issue" data-issue={props.t.issue} role="img" aria-label={ISSUES[props.t.issue].mot} title={ISSUES[props.t.issue].mot}>
        <Icone nom={ISSUES[props.t.issue].icone} taille={14} />
      </span>
      <span class="code-nom">{props.t.nom}</span>
      <Show when={props.t.dit}>
        <span class="code-dossier">
          <bdi>{props.t.dit}</bdi>
        </span>
      </Show>
    </>
  );
  // Un journal ne se lit qu'une fois le test fini.
  const lisible = () => props.t.id !== null && props.t.issue !== "attente";
  const affiche = () => {
    const c = ctx.contenu();
    return c?.t === "journal" && c.id === props.t.id;
  };
  return (
    <Show
      when={lisible()}
      fallback={
        <Show when={props.t.adresse} fallback={<div class="code-ligne sous fixe">{interieur()}</div>}>
          <a class="code-ligne sous" href={props.t.adresse} target="_blank" rel="noopener noreferrer">
            {interieur()}
            <span class="code-mention">
              <Icone nom="fleche" taille={13} />
            </span>
          </a>
        </Show>
      }
    >
      <button
        class="code-ligne sous"
        classList={{ actif: affiche() }}
        title={tr("Lire le journal de {nom}", { nom: props.t.nom })}
        onClick={() => {
          const id = props.t.id!;
          ctx.ouvrirJournal(props.t.nom, id, () => ctx.github.depot().journal(id));
        }}
      >
        {interieur()}
        <span class="code-mention">{tr("Journal")}</span>
      </button>
    </Show>
  );
}

const AVIS = { approuve: "approuve", changements: tr("demande des changements") };

function UnMot(props: { m: Mot }) {
  return (
    <div class="gh-mot" data-avis={props.m.avis}>
      <p class="small">
        <strong>{props.m.auteur}</strong> <Show when={props.m.avis}>{(a) => <span class="gh-avis">{AVIS[a()]}</span>}</Show>{" "}
        <span class="muted">{ilYA(props.m.quand, Date.now())}</span>
      </p>
      <Show when={visible(props.m.texte)}>
        {(t) => (
          <div class="gh-texte">
            <Markdown text={t()} />
          </div>
        )}
      </Show>
    </div>
  );
}

/** Des remarques sur des lignes : y répondre, dire que c'est réglé. */
function UnFil(props: { ctx: ContexteCode; f: Fil; faire: Faire; onAller?: () => void }) {
  const { ctx } = props;
  const [repond, setRepond] = createSignal(false);
  const [deplie, setDeplie] = createSignal(false);
  const [occupe, setOccupe] = createSignal(false);
  const regler = async () => {
    setOccupe(true);
    await props.faire(() => ctx.github.depot().regler(props.f.id, !props.f.regle));
    setOccupe(false);
  };
  return (
    <div class="gh-fil" classList={{ regle: props.f.regle }}>
      <div class="gh-fil-tete small">
        <Show when={props.onAller} fallback={<span class="muted">{props.f.regle ? tr("Réglé") : tr("Remarque")}</span>}>
          <button class="lien-fichier mono" title={tr("Voir ces lignes")} onClick={() => props.onAller!()}>
            {ouDe(nomDe(props.f.chemin), props.f.ligne, props.f.debut)}
          </button>
        </Show>
        <Show when={props.onAller && props.f.ligne === null}>
          <span class="muted">{tr("sur une version d'avant")}</span>
        </Show>
        <Show when={props.f.regle}>
          <button class="petit" aria-expanded={deplie()} onClick={() => setDeplie((x) => !x)}>
            {deplie() ? tr("Replier") : tr("Réglé, revoir")}
          </button>
        </Show>
      </div>
      <Show when={!props.f.regle || deplie()}>
        <For each={props.f.mots}>{(m) => <UnMot m={m} />}</For>
        <Show when={!ctx.seule()}>
          <Show
            when={repond()}
            fallback={
              <div class="gh-gestes">
                <button class="court" onClick={() => setRepond(true)}>{tr("Répondre")}</button>
                <button class="court" disabled={occupe()} onClick={regler}>
                  {props.f.regle ? tr("Rouvrir") : tr("C'est réglé")}
                </button>
              </div>
            }
          >
            <MotCourt
              nom={`fil.${props.f.id}`}
              label={tr("Ta réponse")}
              envoyer={tr("Répondre")}
              onFermer={() => setRepond(false)}
              onEnvoyer={(t) => props.faire(() => ctx.github.depot().repondre(props.f.id, t))}
            />
          </Show>
        </Show>
      </Show>
    </div>
  );
}

/** Un mot à écrire, gardé tant qu'il n'est pas parti. */
function MotCourt(props: {
  nom: string;
  depart?: string;
  label: string;
  envoyer: string;
  onFermer: () => void;
  /** Rend `false` si rien n'est parti : le mot reste. */
  onEnvoyer: (texte: string) => boolean | Promise<boolean>;
}) {
  const [mot, setMot] = champGarde(props.nom);
  const [occupe, setOccupe] = createSignal(false);
  let champ!: HTMLTextAreaElement;
  onMount(() => {
    if (!mot() && props.depart) setMot(props.depart);
    champ.focus({ preventScroll: true });
  });
  const envoyer = async () => {
    if (occupe() || !mot().trim()) return;
    setOccupe(true);
    if (await props.onEnvoyer(mot().trim())) {
      setMot("");
      props.onFermer();
    }
    setOccupe(false);
  };
  return (
    <form class="code-mot" onSubmit={(e) => (e.preventDefault(), void envoyer())}>
      <textarea
        ref={champ}
        aria-label={props.label}
        rows={2}
        value={mot()}
        onInput={(e) => setMot(e.currentTarget.value)}
        on:keydown={(e: KeyboardEvent) => {
          if (e.key === "Escape") {
            e.stopPropagation();
            props.onFermer();
          } else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
            e.preventDefault();
            void envoyer();
          }
        }}
      />
      <div class="gh-gestes">
        <button class="court primary" type="submit" disabled={occupe() || !mot().trim()}>
          {props.envoyer}
        </button>
        <button class="court" type="button" onClick={props.onFermer}>{tr("Annuler")}</button>
      </div>
    </form>
  );
}

/** Sous une ligne de la différence : les remarques de GitHub, et les siennes. */
function SousLigne(props: { ctx: ContexteCode; chemin: string; a: number | null; b: number | null; faire: Faire }) {
  const g = props.ctx.github;
  const fils = () => filsSous(g.detail()?.fils ?? [], props.chemin, props.a, props.b);
  const miennes = () => g.relecture()?.remarques.filter((r) => r.chemin === props.chemin && r.a === props.b) ?? [];
  return (
    <Show when={fils().length + miennes().length > 0}>
      <div class="gh-sous">
        <For each={fils()}>{(f) => <UnFil ctx={props.ctx} f={f} faire={props.faire} />}</For>
        <For each={miennes()}>{(r) => <EnAttente ctx={props.ctx} r={r} />}</For>
      </div>
    </Show>
  );
}

/** Une remarque écrite, pas encore envoyée. */
function EnAttente(props: { ctx: ContexteCode; r: Remarque; onAller?: () => void }) {
  const g = props.ctx.github;
  const retirer = () => {
    const { r } = props;
    const avant = g.relecture()!;
    g.poserRelecture(sansRemarque(avant, r));
    props.ctx.dire(tr("Remarque retirée."), { libelle: tr("Annuler||un geste"), agir: () => g.poserRelecture(avecRemarque(g.relecture(), avant, r)) });
  };
  return (
    <div class="gh-fil attente">
      <div class="gh-fil-tete small">
        <Show when={props.onAller} fallback={<span class="muted">{tr("Pas encore envoyée")}</span>}>
          <button class="lien-fichier mono" title={tr("Voir ces lignes")} onClick={() => props.onAller!()}>
            {ouDe(nomDe(props.r.chemin), props.r.a, props.r.de)}
          </button>
        </Show>
        <button class="icon" aria-label={tr("Retirer la remarque")} title={tr("Retirer la remarque")} onClick={retirer}>
          <Icone nom="supprimer" taille={14} />
        </button>
      </div>
      <p class="gh-ecrit">{props.r.texte}</p>
    </div>
  );
}

/** Le pied d'un fichier de la demande : commenter les lignes choisies, passer au suivant. */
function PiedRelecture(props: {
  ctx: ContexteCode;
  f: FichierDemande;
  choix: () => Plage | null;
  texte: () => string;
  fermer: () => void;
  onSuivant: () => { nom: string; agir: () => void } | undefined;
}) {
  const { ctx } = props;
  const g = ctx.github;
  const [commente, setCommente] = createSignal<Plage | null>(null);
  const agir = () => !ctx.seule() && g.detail()?.etat === "ouverte";
  const deja = (p: Plage) => g.relecture()?.remarques.find((r) => r.chemin === props.f.chemin && r.de === p.de && r.a === p.a)?.texte;
  return (
    <footer class="code-pied small">
      <Show
        when={commente()}
        keyed
        fallback={
          <Show
            when={props.choix()}
            fallback={
              <>
                <span class="code-indice">{agir() ? tr("Appuie sur un numéro de ligne pour la commenter.") : ""}</span>
                <Show when={props.onSuivant()}>
                  {(s) => (
                    <span class="code-pied-gestes">
                      <button class="court" title={s().nom} onClick={() => s().agir()}>
                        {tr("Fichier suivant")}
                        <Icone nom="avancer" taille={14} />
                      </button>
                    </span>
                  )}
                </Show>
              </>
            }
          >
            {(p) => (
              <>
                <span class="mono">{compteLignes(p().de, p().a)}</span>
                <span class="code-pied-gestes">
                  <Show when={!ctx.seule() && ctx.agents().length > 0}>
                    <button
                      class="court"
                      onClick={() => liaisonDe(ctx.sync).citer(citer(props.f.chemin, props.texte(), p().de, p().a))}
                    >
                      <Icone nom="citer" taille={14} />
                      {tr("Citer dans le fil")}
                    </button>
                  </Show>
                  <Show when={agir()}>
                    <button
                      class="court primary"
                      disabled={!commentable(props.f, p())}
                      title={commentable(props.f, p()) ? undefined : tr("GitHub n'accepte une remarque que près d'un changement")}
                      onClick={() => setCommente({ ...p() })}
                    >
                      <Icone nom="fil" taille={14} />
                      {tr("Commenter")}
                    </button>
                  </Show>
                </span>
              </>
            )}
          </Show>
        }
      >
        {(p) => (
          <div class="gh-commenter">
            <span class="mono">{compteLignes(p.de, p.a)}</span>
            <MotCourt
              nom={`remarque.${ctx.sync.projectId}.${g.numero()}.${props.f.chemin}`}
              depart={deja(p)}
              label={tr("Ta remarque")}
              envoyer={tr("Ajouter à ta relecture")}
              onFermer={() => (setCommente(null), props.fermer())}
              onEnvoyer={(texte) => {
                g.poserRelecture(avecRemarque(g.relecture(), g.detail()!, { chemin: props.f.chemin, de: p.de, a: p.a, texte }));
                return true;
              }}
            />
          </div>
        )}
      </Show>
    </footer>
  );
}

/** Ce que l'humain dit de la demande : ses remarques et son avis partent ensemble. */
function TaRelecture(props: { ctx: ContexteCode; d: Detail; faire: Faire; occupe: boolean; onAller: (chemin: string) => void }) {
  const g = props.ctx.github;
  const n = props.d.numero;
  const [mot, setMot] = champGarde(`avis.${props.ctx.sync.projectId}.${n}`);
  const remarques = () => g.relecture()?.remarques ?? [];
  const rien = () => remarques().length === 0 && !mot().trim();
  const envoyer = async (verdict: Verdict, dit: string) => {
    const tete = g.relecture()?.tete ?? props.d.tete;
    const parti = await props.faire(() => g.depot().relire(n, verdict, mot().trim(), tete, remarques().map((r) => ({ ...r }))), dit);
    if (!parti) return;
    setMot("");
    g.poserRelecture(null);
  };
  const avis = () => props.d.etat === "ouverte" && !props.d.moi;
  return (
    <section class="gh-relecture">
      <h5>{props.d.etat === "ouverte" ? tr("Ta relecture") : tr("Ajouter un mot")}</h5>
      <Show when={g.relecture() && g.relecture()!.tete !== props.d.tete}>
        <p class="small gh-attention">{tr("La demande a avancé depuis tes remarques. Les fichiers restent comme tu les as lus jusqu'à ce que tu les envoies.")}</p>
      </Show>
      <For each={remarques()}>{(r) => <EnAttente ctx={props.ctx} r={r} onAller={() => props.onAller(r.chemin)} />}</For>
      <textarea
        aria-label={tr("Ton avis sur la demande")}
        placeholder={remarques().length > 0 ? tr("Un mot sur l'ensemble (facultatif)") : tr("Un mot sur la demande")}
        rows={2}
        value={mot()}
        onInput={(e) => setMot(e.currentTarget.value)}
      />
      <div class="gh-gestes">
        <Show when={avis()}>
          <button class="court primary" disabled={props.occupe} onClick={() => envoyer("approuver", tr("La demande est approuvée."))}>
            <Icone nom="coche" taille={14} />
            {tr("Approuver")}
          </button>
          <button
            class="court"
            disabled={props.occupe || !mot().trim()}
            title={mot().trim() ? undefined : tr("Dis en un mot ce qui doit changer")}
            onClick={() => envoyer("changements", tr("Les changements sont demandés."))}
          >{tr("Demander des changements")}</button>
        </Show>
        <button class="court" disabled={props.occupe || rien()} onClick={() => envoyer("commenter", tr("Envoyé sur GitHub."))}>
          {remarques().length > 0 ? trn(remarques().length, "Envoyer {n} remarque", "Envoyer {n} remarques") : tr("Commenter")}
        </button>
      </div>
    </section>
  );
}

/** Confie à un agent tout ce qui attend : remarques, tests en échec, conflits. */
function Correction(props: { ctx: ContexteCode; d: Detail; git: EtatGit | null; faire: Faire; occupe: boolean; dAbord: boolean }) {
  const { ctx } = props;
  const g = ctx.github;
  const [choisi, setAgent] = createSignal("");
  const agent = () => ctx.agents().find((a) => a.id === choisi()) ?? ctx.agents()[0];
  const quoi = () => aCorriger(props.d, g.relecture());
  const confier = async () => {
    const { d } = props;
    const c = quoi();
    const nom = agent().name;
    const parti = await props.faire(async () => {
      await g.depot().branche(d.numero, d.de, c.conflit ? d.vers : undefined);
      const lus = c.tests.filter((t) => t.id !== null).slice(0, JOURNAUX);
      const joints = await Promise.all(
        lus.map(async (t): Promise<ContextItem[]> => {
          const texte = await g.depot().journal(t.id!).catch(() => "");
          return texte ? [{ id: `journal ${t.id}`, kind: "code", title: tr("Journal : {nom}", { nom: t.nom }), text: texte.slice(-JOURNAL_MAX) }] : [];
        }),
      );
      const texte = demandeCorrection(nom, d, c, "", props.git?.distant?.nom ?? "origin");
      if (!ctx.sync.say(texte, FIL, joints.flat())) throw new Error(tr("Pas envoyé : la connexion est coupée. Rien n'est perdu, réessaie."));
      ctx.dire(tr("{nom} s'en occupe : la demande se mettra à jour quand il aura poussé.", { nom }), { libelle: tr("Voir le fil"), agir: ctx.parler });
    });
    if (parti) g.poserRelecture(null);
  };
  return (
    <Show when={bilanACorriger(quoi())}>
      {(bilan) => (
        <div class="gh-correction">
          <p>
            <strong>{tr("À corriger :")}</strong> {bilan()}.
          </p>
          <Show
            when={!props.d.ailleurs}
            fallback={<p class="small muted">{tr("Cette branche est chez {auteur} : c'est à son auteur de la corriger. Envoie-lui tes remarques.", { auteur: props.d.auteur })}</p>}
          >
            <Show when={ctx.agents().length > 0} fallback={<p class="small muted">{tr("Ajoute un agent au projet pour lui confier la correction.")}</p>}>
              <Show when={props.git && props.git.branche !== props.d.de}>
                <p class="small muted">{tr("Le projet passera de « {branche} » à « {de} ».", { branche: props.git!.branche, de: props.d.de })}</p>
              </Show>
              <div class="gh-gestes">
                <Show when={ctx.agents().length > 1}>
                  <Choix
                    label={tr("Agent qui corrige")}
                    valeur={agent().id}
                    options={ctx.agents().map((a) => ({ valeur: a.id, libelle: a.name }))}
                    onChange={setAgent}
                  />
                </Show>
                <button class="court" classList={{ primary: props.dAbord }} disabled={props.occupe} onClick={confier}>
                  <Icone nom="agent" taille={14} />
                  {ctx.agents().length > 1 ? tr("Faire corriger par cet agent") : tr("Faire corriger par {nom}", { nom: agent().name })}
                </button>
              </div>
            </Show>
          </Show>
        </div>
      )}
    </Show>
  );
}

function Fusionner(props: { d: Detail; onFermer: () => void; onFusionner: (m: Methode, effacer: boolean) => void }) {
  const [garde, garder] = champGarde("fusion.methode");
  // Celle de la dernière fois, si ce dépôt la permet.
  const [methode, setMethode] = createSignal(props.d.methodes.find((m) => m === garde()) ?? props.d.methodes[0] ?? "merge");
  const [effacer, setEffacer] = createSignal(false);
  const tests = () => bilanTests(props.d.tests);
  return (
    <Modal
      title={tr("Fusionner dans « {vers} » ?", { vers: props.d.vers })}
      onClose={props.onFermer}
      pied={
        <>
          <button onClick={props.onFermer}>{tr("Annuler")}</button>
          <button class="primary" autofocus onClick={() => (garder(methode()), props.onFusionner(methode(), effacer()))}>{tr("Fusionner")}</button>
        </>
      }
    >
      <div class="gh-modal">
        <p>
          <strong>{props.d.titre}</strong>
          <br />
          <span class="muted small">
            {tr("{commits} de « {de} », {fichiers}. Une fusion ne s'annule pas d'un clic.", {
              commits: trn(props.d.commits, "{n} commit", "{n} commits"),
              de: props.d.de,
              fichiers: trn(props.d.fichiersEnTout, "{n} fichier", "{n} fichiers"),
            })}
          </span>
        </p>
        <Show when={tests().ton === "mal" || tests().ton === "attention"}>
          <p class="gh-attention" role="alert">
            {tests().texte}.
          </p>
        </Show>
        <fieldset>
          <legend class="small muted">{tr("Dans l'histoire de « {vers} »", { vers: props.d.vers })}</legend>
          <For each={props.d.methodes}>
            {(m) => (
              <label>
                <input type="radio" name="methode" checked={methode() === m} onChange={() => setMethode(m)} />
                <span>
                  {METHODES[m].libelle}
                  <span class="small muted">{METHODES[m].aide}</span>
                </span>
              </label>
            )}
          </For>
        </fieldset>
        <Show when={!props.d.ailleurs && !props.d.effaceSeul}>
          <label>
            <input type="checkbox" checked={effacer()} onChange={(e) => setEffacer(e.currentTarget.checked)} />
            <span>{tr("Effacer « {de} » sur GitHub ensuite", { de: props.d.de })}</span>
          </label>
        </Show>
      </div>
    </Modal>
  );
}
