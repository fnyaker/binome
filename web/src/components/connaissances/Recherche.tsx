// L'onglet « Chercher » de la carte Connaissances : une question, des filtres,
// et des résultats au fil de la frappe.

import { For, Show, createEffect, createMemo, createResource, createSignal, on, onCleanup } from "solid-js";
import { createStore, reconcile } from "solid-js/store";

import {
  type EtatConnaissances,
  type Resultat,
  SOURCES,
  type TypeSource,
  type VueConnaissances,
  creerChercheur,
  morceaux,
  placeDe,
  rang,
} from "../../connaissances";
import type { ConnaissancesApi } from "../../connaissancesApi";
import { compter } from "../../mots";
import type { ProjectSync } from "../../sync";
import { Echec } from "../CodeDifference";
import Icone from "../Icone";
import { Rien } from "../fichier/Outils";
import { tr } from "../../langues/langue";

export default function Recherche(props: {
  sync: ProjectSync;
  api: ConnaissancesApi;
  etat: EtatConnaissances;
  vue: VueConnaissances;
  onVue: (plus: Partial<VueConnaissances>) => void;
  /** Le champ prend la main, puis `onVise`. */
  aViser: boolean;
  onVise: () => void;
  onOuvrir: (r: Resultat) => void;
  /** Absent : aucun agent à qui le dire. */
  onCiter?: (r: Resultat) => void;
  onAllumer: () => void;
}) {
  // Par référence : une recherche rejouée ne redessine pas ce qui n'a pas changé.
  const [trouves, setTrouves] = createStore<{ liste: Resultat[] }>({ liste: [] });
  /** Une réponse est arrivée pour la question en cours, ou pour une d'avant. */
  const [repondu, setRepondu] = createSignal(false);
  const [occupe, setOccupe] = createSignal(false);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const question = () => props.vue.q.trim();
  const chercheur = creerChercheur<{ resultats: Resultat[] }>({
    chercher: props.api.chercher,
    debut: () => setOccupe(true),
    fin: ({ resultats }) => {
      setTrouves("liste", reconcile(resultats, { key: "ref" }));
      setErreur(null);
      setRepondu(true);
      setOccupe(false);
    },
    echec: (texte) => {
      setErreur(texte);
      setOccupe(false);
    },
  });
  onCleanup(chercheur.arreter);
  const demander = (calme?: number) => chercheur.demander(question(), props.vue.types, calme);
  const pret = createMemo(() => props.etat.actif && question() !== "");
  createEffect(
    on([question, () => props.vue.types.join(), pret], ([, , pret], avant) => {
      if (pret) return demander(avant && avant[0] !== question() ? undefined : 0);
      chercheur.arreter();
      setTrouves("liste", []);
      setErreur(null);
      setRepondu(false);
      setOccupe(false);
    }),
  );

  let liste: HTMLUListElement | undefined;
  let champ: HTMLInputElement | undefined;
  createEffect(() => {
    if (!props.aViser) return;
    champ?.focus({ preventScroll: true });
    champ?.select();
    props.onVise();
  });
  // L'index a bougé : la même question se repose, sans bouger la liste sous la main.
  createEffect(
    on(
      () => props.etat,
      (etat) => {
        const enMain = liste?.contains(document.activeElement) || liste?.matches(":hover");
        if (pret() && !enMain && (etat.reste === 0 || trouves.liste.length === 0)) demander(0);
      },
      { defer: true },
    ),
  );

  const [questions] = createResource(
    // Celles d'un projet encore en lecture se complètent quand elle finit.
    () => pret() || !props.etat.actif ? null : props.etat.reste === 0 ? "lu" : "encours",
    () => props.api.questions().catch(() => []),
  );
  const poser = (q: string) => {
    props.onVue({ q });
    champ?.focus({ preventScroll: true });
  };
  const basculer = (t: TypeSource) => {
    const { types } = props.vue;
    props.onVue({ types: types.includes(t) ? types.filter((x) => x !== t) : [...types, t] });
  };

  const lignes = () => [...(liste?.children ?? [])];
  const touche = (e: KeyboardEvent) => {
    if (e.isComposing) return;
    if (e.key === "Enter" && e.target === champ) {
      // Une frappe plus rapide que la réponse n'ouvre pas le résultat d'avant.
      if (!occupe() && trouves.liste[0]) props.onOuvrir(trouves.liste[0]);
      return;
    }
    if (e.key === "Escape" && question()) {
      e.preventDefault();
      return poser("");
    }
    if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    const l = lignes();
    const i = l.findIndex((x) => x.contains(document.activeElement));
    if (i < 0 && e.target !== champ) return;
    const vers = rang(i, e.key, l.length);
    if (vers === null) return;
    e.preventDefault();
    if (vers < 0) return champ?.focus();
    l[vers].querySelector("button")!.focus();
  };

  const place = (r: Resultat) => placeDe(r, props.sync.state, props.sync.chat());
  const Un = (p: { r: Resultat }) => (
    <li class="conn-resultat">
      <button class="conn-ouvrir" onClick={() => props.onOuvrir(p.r)}>
        <Icone nom={SOURCES.find((s) => s.type === p.r.type)?.icone ?? "document"} taille={16} />
        <span class="conn-titre">{p.r.titre || p.r.ref}</span>
        <span class="conn-place" title={place(p.r)}>
          {place(p.r)}
          <Show when={p.r.par.length === 1 && p.r.par[0] === "sens"}>
            <span class="conn-sens" title={tr("Aucun de tes mots, mais une idée proche")}>{" "}{tr("· par le sens")}</span>
          </Show>
        </span>
        <span class="conn-extrait">
          <For each={morceaux(p.r.extrait, p.r.marques)}>{(m) => (m.marque ? <mark>{m.texte}</mark> : <>{m.texte}</>)}</For>
        </span>
      </button>
      <Show when={props.onCiter}>
        {(citer) => (
          <button class="icon" aria-label={tr("Citer dans le fil : {valeur}", { valeur: p.r.titre || p.r.ref })} title={tr("Citer dans le fil")} onClick={() => citer()(p.r)}>
            <Icone nom="citer" taille={16} />
          </button>
        )}
      </Show>
    </li>
  );

  return (
    <Show
      when={props.etat.actif}
      fallback={
        <div class="conn-corps">
          <Rien icone="recherche" titre={tr("La recherche est éteinte pour ce projet.")}>
            <p>{tr("Allumée, elle retrouve ses fichiers, ses cartes, ses documents et ses messages. Rien ne quitte ce PC.")}</p>
            <button class="court" onClick={props.onAllumer}>{tr("Ouvrir le réglage")}</button>
          </Rien>
        </div>
      }
    >
      <div class="conn-corps" ref={(e) => e.addEventListener("keydown", touche)}>
        <div class="code-recherche">
          <span class="code-champ">
            <Icone nom="recherche" taille={16} />
            <input
              ref={champ}
              type="search"
              aria-label={tr("Chercher dans le projet")}
              placeholder={tr("Chercher dans le projet")}
              value={props.vue.q}
              onInput={(e) => props.onVue({ q: e.currentTarget.value })}
            />
          </span>
        </div>
        <div class="conn-filtres" role="group" aria-label={tr("Chercher seulement dans")}>
          <For each={SOURCES}>
            {(s) => (
              <button class="puce" aria-pressed={props.vue.types.includes(s.type)} onClick={() => basculer(s.type)}>
                {s.nom}
              </button>
            )}
          </For>
        </div>
        <Show when={props.etat.erreur}>{(e) => <p class="code-erreur small" role="alert">{e()}</p>}</Show>
        <Show
          when={question()}
          fallback={
            <div class="conn-depart">
              <Show
                when={(questions()?.length ?? 0) > 0}
                fallback={
                  <Show when={!questions.loading}>
                    <Rien icone="livre" titre={tr("Tout le projet, en une question.")}>
                      <p>{tr("Ce que contiennent ses fichiers, ses cartes, ses documents et ses messages se retrouvera ici.")}</p>
                    </Rien>
                  </Show>
                }
              >
                <h4 class="etiquette">{tr("Essaie par exemple")}</h4>
                <For each={questions()}>
                  {(q) => (
                    <button class="code-ligne" onClick={() => poser(q)}>
                      <Icone nom="recherche" taille={15} />
                      <span class="code-nom">{q}</span>
                    </button>
                  )}
                </For>
              </Show>
            </div>
          }
        >
          <Show when={erreur()}>{(e) => <Echec texte={e()} onReessayer={() => demander(0)} />}</Show>
          <Show when={!erreur()}>
            <Show
              when={trouves.liste.length > 0}
              fallback={
                <Show when={repondu() && !occupe()} fallback={<p class="code-attente">{tr("Recherche…")}</p>}>
                  <Rien icone="recherche" titre={tr("Rien trouvé pour « {question} ».", { question: question() })}>
                    <Show
                      when={props.vue.types.length > 0}
                      fallback={
                        <p>{props.etat.reste > 0 ? tr("Le projet est encore en cours de lecture : la suite s'affichera ici.") : tr("Essaie un autre mot, ou une question plus courte.")}</p>
                      }
                    >
                      <button class="court" onClick={() => props.onVue({ types: [] })}>{tr("Chercher partout")}</button>
                    </Show>
                  </Rien>
                </Show>
              }
            >
              <p class="conn-compte" role="status">
                {compter(trouves.liste.length, "résultat")}
              </p>
              <ul class="conn-liste" role="list" ref={liste} aria-busy={occupe()}>
                <For each={trouves.liste}>{(r) => <Un r={r} />}</For>
              </ul>
            </Show>
          </Show>
        </Show>
      </div>
    </Show>
  );
}
