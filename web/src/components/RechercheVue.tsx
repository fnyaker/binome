// La carte Recherche (docs/recherche.md) : la question, les agents qui
// cherchent, puis la réponse et ses sources. Le flux « Recherche approfondie »
// remplit l'état de la carte ; elle le lit.

import { For, type JSX, Match, Show, Switch, createEffect, createMemo, createResource, createSignal, on, onMount } from "solid-js";

import { api } from "../api";
import { direEtat, enCours } from "../flux/recits";
import {
  FLUX_RECHERCHE,
  type Rapport,
  type Source,
  champFlux,
  echecDe,
  enMarkdown,
  etapesSuivies,
  lireDemande,
  lirePlan,
  lireRapport,
  morceaux,
  siteDe,
  verifiees,
} from "../recherche";
import type { ProjectSync } from "../sync";
import ActionsCarte from "./ActionsCarte";
import BoutonCopier from "./BoutonCopier";
import { PermissionCard } from "./ChatPanel";
import Icone from "./Icone";
import Markdown from "./Markdown";
import { AvisCarte, creerAvis, retenirMolette, retenirTouche } from "./avisCarte";
import { creerHeure, dureeDe } from "./flux/SuiviFlux";
import { Case } from "./flux/reglages";
import "../code.css";
import "../flux.css";
import "../recherche.css";
import { tr } from "../langues/langue";

const FACONS = [
  { rapide: false, nom: tr("Approfondie"), dit: tr("Trois agents cherchent en même temps, un autre recoupe leurs sources. Compte plusieurs minutes, et six passages d'agent.") },
  { rapide: true, nom: tr("Rapide"), dit: tr("Un seul agent cherche et répond, sans recoupement.") },
];

function Texte(props: { texte: string; sources: Source[] }) {
  const cite = (t: string) => (
    <For each={morceaux(t, props.sources)}>
      {(m) => (
        <Show when={typeof m !== "string" && m} fallback={m as string}>
          {(c) => <Citation n={c().n} source={c().source} />}
        </Show>
      )}
    </For>
  );
  return <Markdown text={props.texte} texte={cite} />;
}

function Citation(props: { n: number; source: Source }) {
  const Numero = () => (
    <>
      <span>[</span>
      {props.n}
      <span>]</span>
    </>
  );
  return (
    <Show when={props.source.url} fallback={<span class="rech-cite" title={props.source.titre}><Numero /></span>}>
      {(url) => (
        <a class="rech-cite" href={url()} target="_blank" rel="noopener noreferrer" title={props.source.titre} aria-label={tr("Source {n} : {titre}", { n: props.n, titre: props.source.titre })}>
          <Numero />
        </a>
      )}
    </Show>
  );
}

function UneSource(props: { source: Source }) {
  return (
    <li>
      <Show when={props.source.url} fallback={<span>{props.source.titre}</span>}>
        {(url) => (
          <a href={url()} target="_blank" rel="noopener noreferrer">
            {props.source.titre}
          </a>
        )}
      </Show>
      <span class="rech-source-dit">
        {[props.source.url && siteDe(props.source.url), props.source.date].filter(Boolean).join(" · ")}
        <Show when={props.source.verifiee}>
          <span class="rech-recoupee">
            <Icone nom="coche" taille={12} />
            {tr("Recoupée")}
          </span>
        </Show>
      </span>
    </li>
  );
}

function VueRapport(props: { question: string; rapport: Rapport; seule: boolean; onNouvelle: () => void }) {
  const r = () => props.rapport;
  return (
    <article class="rech-page" aria-label={tr("Rapport")}>
      <h3 class="rech-question">{props.question}</h3>
      <Show when={r().reponse}>
        <div class="rech-reponse">
          <Texte texte={r().reponse} sources={r().sources} />
        </div>
      </Show>
      <div class="rech-barre">
        <Show when={r().confiance}>
          {(c) => (
            <span class="rech-confiance" data-ton={c()}>{tr("Confiance {c}", { c: c() })}</span>
          )}
        </Show>
        <BoutonCopier texte={() => enMarkdown(props.question, r())} libelle={tr("Copier le rapport")} />
        <Show when={!props.seule}>
          <button class="court" onClick={props.onNouvelle}>
            <Icone nom="recherche" taille={14} />
            {tr("Nouvelle recherche")}
          </button>
        </Show>
      </div>
      <Show when={r().rapport}>
        <div class="rech-rapport">
          <Texte texte={r().rapport} sources={r().sources} />
        </div>
      </Show>
      <Show when={r().limites}>
        <section class="rech-limites">
          <h4 class="etiquette">{tr("Ce qui reste incertain")}</h4>
          <Texte texte={r().limites} sources={r().sources} />
        </section>
      </Show>
      <section class="rech-sources">
        <h4 class="etiquette">
          {tr("Sources")} <span class="muted">{verifiees(r().sources)}</span>
        </h4>
        <Show when={r().sources.length > 0} fallback={<p class="muted">{tr("Aucune source : ne t'y fie pas sans vérifier.")}</p>}>
          <ol>
            <For each={r().sources}>{(s) => <UneSource source={s} />}</For>
          </ol>
        </Show>
      </section>
    </article>
  );
}

export default function RechercheVue(props: {
  sync: ProjectSync;
  id: string;
  onReglages: () => void;
  /** Comme pour les autres cartes : voir CarteVue. */
  entete: (actions: JSX.Element) => JSX.Element;
  onSupprimer?: () => void;
  repliees?: boolean;
  agrandie?: boolean;
  onAgrandir?: () => void;
  onPleinEcran?: () => void;
}) {
  const { sync } = props;
  const avis = creerAvis();
  const etat = () => (sync.state.elements[props.id]?.etat ?? {}) as Record<string, unknown>;
  const demande = createMemo(() => lireDemande(etat()["recherche:demande"]));
  const plan = createMemo(() => lirePlan(etat()["recherche:plan"]));
  const rapport = createMemo(() => lireRapport(etat()["recherche:rapport"]));

  // ---- L'exécution qui remplit la carte ------------------------------------------

  /** Lancée d'ici, le temps que la carte l'apprenne. */
  const [lancee, setLancee] = createSignal<string | null>(null);
  const execution = () => lancee() ?? (typeof etat().execution === "string" ? (etat().execution as string) : null);
  createEffect(on(() => etat().execution, () => setLancee(null), { defer: true }));
  /** Avec le dessin du flux, que l'annonce du moteur n'a pas. */
  const [detail] = createResource(execution, (e) => api.flux.recit(sync.projectId, e).catch(() => null));
  const recit = () => sync.flux().find((r) => r.id === execution()) ?? (detail.loading ? null : detail()) ?? null;
  const cherche = () => (recit() ? enCours(recit()!) : lancee() !== null);
  const echec = () => (recit() && !rapport() ? echecDe(recit()!) : null);
  const etapes = () => (recit() ? etapesSuivies(recit()!, detail.latest?.definition, demande()?.rapide === true, plan(), sync.chat().permissions) : []);
  const heure = creerHeure(cherche);

  // ---- La question ---------------------------------------------------------------

  const [question, setQuestion] = createSignal("");
  const [rapide, setRapide] = createSignal(false);
  const [web, setWeb] = createSignal(false);
  const [nouvelle, setNouvelle] = createSignal(false);
  const [envoi, setEnvoi] = createSignal(false);
  // Celle qu'un agent propose, ou celle d'avant, à reprendre.
  createEffect(
    on(demande, (d) => {
      if (!d) return;
      setQuestion(d.question);
      setRapide(d.rapide);
    }),
  );
  let champ: HTMLTextAreaElement | undefined;
  const autre = () => {
    setNouvelle(true);
    champ?.focus();
    champ?.select();
  };
  const lancer = async (e: Event) => {
    e.preventDefault();
    if (!question().trim() || envoi()) return;
    setEnvoi(true);
    avis.effacer();
    try {
      const { execution } = await api.flux.rechercher(sync.projectId, props.id, FLUX_RECHERCHE, champFlux(props.id, question(), rapide()), web());
      if (etat().execution !== execution) setLancee(execution);
      setNouvelle(false);
      setWeb(false);
    } catch (e) {
      avis.echouer(e);
    } finally {
      setEnvoi(false);
    }
  };
  const arreter = () => api.flux.arreter(sync.projectId, execution()!).catch(avis.echouer);

  let corps!: HTMLDivElement;
  onMount(() => {
    corps.addEventListener("keydown", retenirTouche);
    corps.addEventListener("wheel", retenirMolette, { passive: true });
  });

  const Formulaire = () => (
    <form class="rech-page" aria-label={tr("Lancer une recherche")} onSubmit={(e) => void lancer(e)}>
      <Show when={echec()}>
        {(t) => (
          <p class="rech-echec" role="alert">
            <strong>{tr("Pas de réponse.")}</strong> {t()}
          </p>
        )}
      </Show>
      <label class="rech-champ">
        {tr("Ce que tu veux savoir")}
        <textarea
          ref={champ}
          rows={4}
          value={question()}
          disabled={sync.readOnly()}
          placeholder={tr("Une question précise, avec ce qui compte pour toi : pays, budget, date…")}
          onInput={(e) => setQuestion(e.currentTarget.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) void lancer(e);
          }}
        />
      </label>
      <fieldset class="rech-facons" disabled={sync.readOnly()}>
        <legend>{tr("Façon de chercher")}</legend>
        <For each={FACONS}>
          {(f) => (
            <label>
              <input type="radio" name={`facon-${props.id}`} checked={rapide() === f.rapide} onChange={() => setRapide(f.rapide)} />
              <span>
                <strong>{f.nom}</strong>
                <span class="muted small">{f.dit}</span>
              </span>
            </label>
          )}
        </For>
      </fieldset>
      <Show when={!sync.readOnly()}>
        <Case
          nom={tr("Lire le web sans me demander")}
          aide={tr("Pour cette recherche seulement. Sinon, chaque nouveau site peut t'être demandé. Le risque : une page piégée peut pousser un agent à envoyer ailleurs ce qu'il lit du projet.")}
          valeur={web()}
          onChange={setWeb}
        />
        <div class="rech-gestes">
          <button type="submit" class="primary" disabled={envoi() || !question().trim()}>{tr("Lancer la recherche")}</button>
          <Show when={nouvelle()}>
            <button type="button" class="ghost" onClick={() => setNouvelle(false)}>{tr("Revenir au rapport")}</button>
          </Show>
        </div>
      </Show>
    </form>
  );

  const EnRoute = () => (
    <section class="rech-page" aria-label={tr("Recherche en cours")}>
      <h3 class="rech-question">{demande()?.question ?? question()}</h3>
      <div class="rech-barre">
        <span class="muted" role="status">
          {recit() ? `${direEtat(recit()!)}, ${dureeDe(recit()!, heure())}` : tr("La recherche part…")}
        </span>
        <Show when={!sync.readOnly() && execution()}>
          <button class="court" onClick={() => void arreter()}>
            <Icone nom="stop" taille={14} />
            {tr("Arrêter")}
          </button>
        </Show>
      </div>
      <Show when={plan().comprise}>{(c) => <p class="muted">{c()}</p>}</Show>
      <ol class="rech-etapes">
        <For each={etapes()}>
          {(e) => (
            <li data-etat={e.etat} data-attend={e.demandes.length > 0 ? "" : undefined}>
              <span class="rech-point" aria-hidden="true">
                <Show when={e.etat === "finie" || e.etat === "echouee"}>
                  <Icone nom={e.etat === "finie" ? "coche" : "fermer"} taille={12} />
                </Show>
              </span>
              <strong>{e.nom}</strong>
              <span class="rech-etape-dit">{e.dit}</span>
              <Show when={e.detail}>
                <p>{e.detail}</p>
              </Show>
              <For each={e.demandes}>{(p) => <PermissionCard permission={p} sync={sync} />}</For>
            </li>
          )}
        </For>
      </ol>
    </section>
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
      <div class="carte-corps code recherche" ref={corps}>
        <AvisCarte a={avis} />
        <Switch fallback={<Formulaire />}>
          <Match when={cherche()}>
            <EnRoute />
          </Match>
          <Match when={!nouvelle() && rapport()}>
            {(r) => <VueRapport question={demande()?.question ?? ""} rapport={r()} seule={sync.readOnly()} onNouvelle={autre} />}
          </Match>
        </Switch>
      </div>
    </>
  );
}
