// La liste des annotations d'un fichier (docs/fichier.md § 3), à côté de lui ;
// carte étroite, dessous.

import { For, Show, createEffect, createSignal, on, onMount } from "solid-js";

import { type AnnotationLue, estAncienne, lieuDe } from "../../annotations";
import { champGarde } from "../../brouillons";
import { compter } from "../../mots";
import { ilYA } from "../../quand";
import Icone from "../Icone";
import MenuBouton, { GesteMenu } from "../MenuBouton";
import type { ContexteFichier } from "./contexte";
import { defilerVers } from "./defiler";
import { Bouton } from "./Outils";
import { tr } from "../../langues/langue";

/** Le bouton de l'en-tête : combien attendent, et la liste. */
export function BoutonAnnotations(props: { f: ContexteFichier }) {
  const { annoter } = props.f;
  const ouvertes = () => annoter.liste().filter((a) => a.etat === "ouverte").length;
  return (
    <button
      class="icon fichier-compte"
      aria-pressed={annoter.ouvert()}
      aria-label={ouvertes() ? tr("Annotations ({ouvertes})", { ouvertes: ouvertes() }) : tr("Annotations")}
      title={tr("Annotations")}
      onClick={() => annoter.setOuvert(!annoter.ouvert())}
    >
      <Icone nom="note" taille={16} />
      <Show when={ouvertes()}>
        <span class="mono">{ouvertes()}</span>
      </Show>
    </button>
  );
}

const COMMENT: Partial<Record<string, string>> = {
  pdf: tr("Touche le crayon, puis trace un cadre sur une page."),
  document: tr("Touche le crayon, puis trace un cadre sur une page."),
  image: tr("Touche le crayon, puis trace un cadre sur l'image."),
  audio: tr("Arrête-toi à un instant, puis « Annoter »."),
  video: tr("Arrête-toi à un instant, puis « Annoter »."),
  markdown: tr("Choisis un passage, puis « Annoter »."),
  mermaid: tr("Choisis des lignes dans « Source », puis « Annoter »."),
  html: tr("Choisis des lignes dans « Source », puis « Annoter »."),
  texte: tr("Choisis des lignes, puis « Annoter »."),
};

export default function Annotations(props: { f: ContexteFichier }) {
  const { f } = props;
  const { annoter } = f;
  const [resolues, setResolues] = createSignal(false);
  const parEtat = (etat: string) => annoter.liste().filter((a) => a.etat === etat);
  const montrees = () => [...parEtat("ouverte"), ...annoter.liste().filter((a) => a.etat !== "ouverte" && (resolues() || a.id === annoter.choisie()))];
  let liste!: HTMLUListElement;
  // Une zone touchée sur la page se retrouve dans la liste.
  createEffect(
    on([annoter.choisie, montrees], ([c], avant) => {
      if (!c || c === avant?.[0]) return;
      queueMicrotask(() => {
        const ligne = liste?.querySelector(`[data-id-annotation="${CSS.escape(c)}"]`);
        if (ligne) defilerVers(liste, ligne, "proche");
      });
    }),
  );
  return (
    <aside class="fichier-annotations" aria-label={tr("Annotations")}>
      <header>
        <strong>{tr("Annotations")}</strong>
        <Show when={parEtat("resolue").length > 0}>
          <button class="court" aria-pressed={resolues()} onClick={() => setResolues((r) => !r)}>
            {compter(parEtat("resolue").length, "résolue")}
          </button>
        </Show>
        <Bouton nom="fermer" libelle={tr("Fermer les annotations")} onClick={() => annoter.setOuvert(false)} />
      </header>
      <Show when={annoter.brouillon()}>{(b) => <Nouvelle f={f} ou={b().ou} extrait={b().extrait} />}</Show>
      <ul ref={liste} role="list">
        <For
          each={montrees().map((a) => a.id)}
          fallback={
            <Show when={!annoter.brouillon()}>
              <li class="fichier-annotations-vide">
                <p>{parEtat("resolue").length > 0 ? tr("Tout est résolu.") : tr("Rien d'annoté.")}</p>
                <Show when={f.annotable() && COMMENT[f.infos().vue]}>{(c) => <p class="small">{c()}</p>}</Show>
              </li>
            </Show>
          }
        >
          {(id) => {
            // Un agent y répond : la ligne reste, son contenu change.
            let connue = annoter.liste().find((a) => a.id === id)!;
            const a = () => (connue = annoter.liste().find((x) => x.id === id) ?? connue);
            return <Une f={f} a={a()} />;
          }}
        </For>
      </ul>
    </aside>
  );
}

/** Un champ qui grandit peu, envoyé par Ctrl+Entrée. */
function Mot(props: { valeur: string; onInput: (t: string) => void; onValider: () => void; onEchap: () => void }) {
  let champ!: HTMLTextAreaElement;
  onMount(() => champ.focus({ preventScroll: true }));
  return (
    <textarea
      ref={champ}
      rows={3}
      aria-label={tr("Ta remarque")}
      placeholder={tr("Ta remarque")}
      value={props.valeur}
      onInput={(e) => props.onInput(e.currentTarget.value)}
      on:keydown={(e: KeyboardEvent) => {
        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          props.onEchap();
        } else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
          e.preventDefault();
          props.onValider();
        }
      }}
    />
  );
}

function Nouvelle(props: { f: ContexteFichier; ou: AnnotationLue["ou"]; extrait: string }) {
  const { f } = props;
  const [mot, setMot] = champGarde(`annotation.${f.sync.projectId}.${f.id}`);
  const [occupe, setOccupe] = createSignal(false);
  const garder = async () => {
    if (!mot().trim()) return;
    await f.annoter.garder(mot().trim());
    setMot("");
  };
  const citer = async () => {
    setOccupe(true);
    try {
      await f.annoter.citer(props.ou, props.extrait);
      f.annoter.abandonner();
    } catch (e) {
      f.echouer(e);
    }
    setOccupe(false);
  };
  return (
    <form class="fichier-annotation nouvelle" aria-label={tr("Nouvelle annotation")} onSubmit={(e) => (e.preventDefault(), void garder())}>
      <span class="mono small">{lieuDe(props.ou)}</span>
      <Show when={props.extrait}>
        <blockquote class="small">{props.extrait}</blockquote>
      </Show>
      <Mot valeur={mot()} onInput={setMot} onValider={() => void garder()} onEchap={f.annoter.abandonner} />
      <div class="fichier-annotation-gestes">
        <button class="court" type="button" onClick={f.annoter.abandonner}>{tr("Annuler")}</button>
        <Show when={f.annoter.agents().length > 0}>
          <button class="court" type="button" disabled={occupe()} title={tr("Joint cet endroit à ton message, sans l'annoter")} onClick={citer}>{tr("Citer dans le fil")}</button>
        </Show>
        <button class="court primary" type="submit" title={tr("Garder (Ctrl+Entrée)")} disabled={!mot().trim()}>{tr("Garder")}</button>
      </div>
    </form>
  );
}

function Une(props: { f: ContexteFichier; a: AnnotationLue }) {
  const { f } = props;
  const { annoter } = f;
  const [modifie, setModifie] = createSignal<string | null>(null);
  const [envoi, setEnvoi] = createSignal(false);
  const finir = () => {
    const t = modifie()?.trim();
    if (!t) return;
    if (t !== props.a.texte) annoter.modifier(props.a.id, t);
    setModifie(null);
  };
  const envoyer = async (agent: { id: string; name: string }) => {
    setEnvoi(true);
    try {
      await annoter.envoyer(props.a, agent);
    } catch (e) {
      f.echouer(e);
    }
    setEnvoi(false);
  };
  const ancienne = () => estAncienne(props.a.ou, annoter.vue()?.etendue() ?? {});
  const resolue = () => props.a.etat === "resolue";
  return (
    <li class="fichier-annotation" classList={{ choisie: annoter.choisie() === props.a.id, resolue: resolue() }} data-id-annotation={props.a.id}>
      <div class="fichier-annotation-tete small">
        <button class="lien-fichier mono" title={tr("Y aller")} disabled={ancienne()} onClick={() => annoter.choisir(props.a)}>
          {lieuDe(props.a.ou)}
        </button>
        <Show when={ancienne()}>
          <span class="etiquette">{tr("ancienne version")}</span>
        </Show>
        <span class="muted">
          {props.a.auteur}, {ilYA(props.a.quand, Date.now())}
        </span>
      </div>
      <Show when={props.a.extrait}>
        <blockquote class="small" title={props.a.extrait}>
          {props.a.extrait}
        </blockquote>
      </Show>
      <Show when={modifie() !== null} fallback={<p>{props.a.texte}</p>}>
        <Mot valeur={modifie()!} onInput={setModifie} onValider={finir} onEchap={() => setModifie(null)} />
        <div class="fichier-annotation-gestes">
          <button class="court" onClick={() => setModifie(null)}>{tr("Annuler")}</button>
          <button class="court primary" disabled={!modifie()?.trim()} onClick={finir}>{tr("Garder")}</button>
        </div>
      </Show>
      <For each={props.a.reponses}>
        {(r) => (
          <div class="fichier-reponse">
            <span class="muted small">
              {r.auteur}, {ilYA(r.quand, Date.now())}
            </span>
            <p>{r.texte}</p>
          </div>
        )}
      </For>
      <Show when={!f.seule() && modifie() === null}>
        <div class="fichier-annotation-gestes">
          <Show when={!resolue()} fallback={<button class="court" onClick={() => annoter.resoudre(props.a.id, false)}>{tr("Rouvrir")}</button>}>
            <Show when={annoter.agents().length > 0 && !ancienne()}>
              <Show
                when={annoter.agents().length > 1}
                fallback={
                  <button class="court" disabled={envoi()} onClick={() => void envoyer(annoter.agents()[0])}>
                    {envoi() ? tr("Envoi…") : tr("Envoyer à {name}", { name: annoter.agents()[0].name })}
                  </button>
                }
              >
                <MenuBouton icone="envoyer" libelle={tr("Envoyer à…")} taille={15}>
                  {(fermer) => <For each={annoter.agents()}>{(g) => <GesteMenu fermer={fermer} nom={tr("Envoyer à {name}", { name: g.name })} agir={() => void envoyer(g)} />}</For>}
                </MenuBouton>
              </Show>
            </Show>
            <span class="fichier-annotation-fin">
              <Bouton nom="crayon" libelle={tr("Modifier")} onClick={() => setModifie(props.a.texte)} />
              <Bouton nom="coche" libelle={tr("Résoudre")} onClick={() => annoter.resoudre(props.a.id, true)} />
            </span>
          </Show>
          <Bouton nom="supprimer" libelle={tr("Effacer")} onClick={() => annoter.effacer(props.a)} />
        </div>
      </Show>
    </li>
  );
}
