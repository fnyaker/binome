// Écrire une méthode, neuve ou non. Le navigateur garde ce qu'on tape jusqu'à
// l'enregistrement ; si elle a changé entre-temps, l'humain choisit.

import { For, Show, createSignal, createUniqueId, onMount, untrack } from "solid-js";

import { champGarde } from "../../brouillons";
import { blocs, lignes, rangees } from "../../differences";
import {
  type BrouillonMethode,
  type EtatMethodes,
  type MethodeEntiere,
  NEUVE,
  NOM_MAX,
  OUTILS_MAX,
  brouillonDe,
  champsDifferents,
  cleBrouillon,
  enListe,
  lireBrouillon,
  nomDepuis,
  refusMethode,
  versSaisie,
} from "../../methodes";
import { type MethodesApi, enregistrerMethode } from "../../methodesApi";
import { Confirmer } from "../Champs";
import Icone from "../Icone";
import { Segments } from "../fichier/Outils";

export default function Editeur(props: {
  api: MethodesApi;
  projet: string;
  /** Celle de la méthode, ou `NEUVE`. */
  cle: string;
  depart: BrouillonMethode;
  etat: EtatMethodes;
  onEnregistree: (m: MethodeEntiere) => void;
  /** Montre celle qui est à sa place ; un texte pas enregistré reste gardé. */
  onVoir: (m: MethodeEntiere) => void;
  onAbandon: () => void;
}) {
  const id = createUniqueId();
  const { api, cle, projet } = props;
  const neuve = cle === NEUVE;
  const [garde, garder] = champGarde(cleBrouillon(projet, cle));
  const [b, setB] = createSignal<BrouillonMethode>(lireBrouillon(garde()) ?? untrack(() => props.depart));
  const [refus, setRefus] = createSignal<string | null>(null);
  const [conflit, setConflit] = createSignal<{ autre: MethodeEntiere | null } | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  const changer = (plus: Partial<BrouillonMethode>) => {
    setRefus(null);
    setB((v) => ({ ...v, ...plus }));
    garder(JSON.stringify(b()));
  };
  const abandonner = () => {
    garder("");
    props.onAbandon();
  };
  const enregistrer = async () => {
    setConflit(null);
    if (neuve && b().nom !== nomDepuis(b().nom)) changer({ nom: nomDepuis(b().nom) });
    // En remplacer une, c'est l'avoir vue : `empreinte` le dit.
    setRefus(refusMethode(b(), neuve && b().empreinte === null ? props.etat.methodes : []));
    if (refus() || occupe()) return;
    setOccupe(true);
    try {
      const r = await enregistrerMethode(api, b());
      if ("conflit" in r) setConflit({ autre: r.conflit });
      else {
        garder("");
        props.onEnregistree(r.methode);
      }
    } catch (e) {
      setRefus((e as Error).message);
    }
    setOccupe(false);
  };
  /** La mienne l'emporte sur celle qu'on vient de me montrer. */
  const garderLaMienne = (autre: MethodeEntiere | null) => {
    changer({ source: b().source === "livree" ? "projet" : b().source, empreinte: autre?.empreinte ?? null });
    void enregistrer();
  };

  let premier!: HTMLElement;
  onMount(() => premier.focus({ preventScroll: true }));
  const restants = () => props.etat.outils.filter((o) => !b().outils.includes(o.nom));
  const nomOutil = (o: string) => props.etat.outils.find((x) => x.nom === o)?.libelle ?? o;
  const titre = () => (neuve ? "Nouvelle méthode" : `Modifier ${b().nom}`);

  return (
    <section
      class="meth-saisie"
      role="form"
      aria-label={titre()}
      on:keydown={(e: KeyboardEvent) => {
        if (e.key !== "Enter" || !(e.ctrlKey || e.metaKey)) return;
        e.preventDefault();
        void enregistrer();
      }}
    >
      <header class="code-tete">
        <span class="code-titre">
          <strong>{titre()}</strong>
          <Show when={!neuve && b().source !== "projet"}>
            <span class="muted small">{b().source === "commun" ? "Elle change pour tous les projets." : "Ta version vaudra pour ce projet ; celle de Binome reste."}</span>
          </Show>
        </span>
      </header>
      <div class="meth-page">
        <Show when={conflit()}>{(c) => <Conflit autre={c().autre} />}</Show>
        <Show when={neuve}>
          <div class="meth-champ">
            <span class="meth-label">Pour</span>
            <Segments
              libelle="Pour"
              valeur={b().source}
              options={[
                { id: "projet", libelle: "Ce projet" },
                { id: "commun", libelle: "Tous les projets" },
              ]}
              onChange={(source) => changer({ source, empreinte: null })}
            />
          </div>
          <div class="meth-champ">
            <label for={`${id}-nom`}>Nom</label>
            <input
              ref={(e) => (premier = e)}
              id={`${id}-nom`}
              class="mono"
              aria-describedby={`${id}-nom-aide`}
              placeholder="corriger-un-bug"
              value={b().nom}
              onInput={(e) => changer({ nom: e.currentTarget.value, empreinte: null })}
              onChange={(e) => changer({ nom: nomDepuis(e.currentTarget.value) })}
            />
            <p id={`${id}-nom-aide`} class="meth-aide">
              Des minuscules, des chiffres et des tirets, {NOM_MAX} au plus. Il ne change plus ensuite.
            </p>
          </div>
        </Show>
        <div class="meth-champ">
          <label for={`${id}-description`}>À quoi elle sert</label>
          <textarea
            ref={(e) => {
              if (!neuve) premier = e;
            }}
            id={`${id}-description`}
            rows={2}
            aria-describedby={`${id}-description-aide`}
            placeholder="Trouver la cause d'un bug avant de le corriger."
            value={b().description}
            onInput={(e) => changer({ description: e.currentTarget.value })}
          />
          <p id={`${id}-description-aide`} class="meth-aide">
            L'agent choisit d'après cette phrase.
          </p>
        </div>
        <div class="meth-champ">
          <label for={`${id}-mots`}>Ce qu'on dit en la demandant</label>
          <textarea
            id={`${id}-mots`}
            rows={2}
            aria-describedby={`${id}-mots-aide`}
            placeholder="ça plante, ne marche plus, erreur"
            value={b().mots}
            onInput={(e) => changer({ mots: e.currentTarget.value })}
          />
          <p id={`${id}-mots-aide`} class="meth-aide">
            Séparés par des virgules, les plus parlants d'abord.
          </p>
        </div>
        <div class="meth-champ">
          <label for={`${id}-texte`}>Comment s'y prendre</label>
          <textarea
            id={`${id}-texte`}
            class="mono"
            rows={12}
            placeholder={"1. Refais le bug.\n2. Trouve sa cause.\n3. Écris un test qui échoue, puis corrige."}
            value={b().texte}
            onInput={(e) => changer({ texte: e.currentTarget.value })}
          />
        </div>
        <Show when={b().outils.length > 0 || restants().length > 0}>
          <div class="meth-champ">
            <label for={`${id}-outils`}>La donner aussi quand l'agent se sert de</label>
            <Show when={b().outils.length > 0}>
              <ul class="meth-outils" role="list" aria-label="Outils choisis">
                <For each={b().outils}>
                  {(o) => (
                    <li>
                      {nomOutil(o)}
                      <button
                        class="icon"
                        aria-label={`Retirer ${nomOutil(o)}`}
                        title={`Retirer ${nomOutil(o)}`}
                        onClick={() => changer({ outils: b().outils.filter((x) => x !== o) })}
                      >
                        <Icone nom="fermer" taille={12} />
                      </button>
                    </li>
                  )}
                </For>
              </ul>
            </Show>
            <select
              id={`${id}-outils`}
              disabled={restants().length === 0 || b().outils.length >= OUTILS_MAX}
              onChange={(e) => {
                const nom = e.currentTarget.value;
                e.currentTarget.value = "";
                if (nom) changer({ outils: [...b().outils, nom] });
              }}
            >
              <option value="">Choisir un outil de Binome…</option>
              <For each={restants()}>{(o) => <option value={o.nom}>{o.libelle}</option>}</For>
            </select>
          </div>
        </Show>
        <Show when={b().outils.length > 0}>
          <div class="meth-champ">
            <span class="meth-label">Après cet outil</span>
            <Segments
              libelle="Après cet outil"
              valeur={b().rigueur}
              options={[
                { id: "rappeler", libelle: "Donner son texte" },
                { id: "proposer", libelle: "Dire son nom" },
              ]}
              onChange={(rigueur) => changer({ rigueur })}
            />
          </div>
        </Show>
      </div>
      <footer class="meth-saisie-pied">
        <Show when={refus()}>
          <span class="error small" role="alert">
            {refus()}
          </span>
        </Show>
        <Show
          when={garde()}
          fallback={
            <button class="court" onClick={abandonner}>
              Annuler
            </button>
          }
        >
          <Confirmer nom="Annuler" confirme="Perdre ce que j'ai écrit" onOui={abandonner} />
        </Show>
        <button class="court primary" title="Enregistrer (Ctrl+Entrée)" disabled={occupe()} onClick={() => void enregistrer()}>
          Enregistrer
        </button>
      </footer>
    </section>
  );

  function Conflit(p: { autre: MethodeEntiere | null }) {
    const different = () => (p.autre ? champsDifferents(versSaisie(brouillonDe(p.autre)), versSaisie(b())) : []);
    return (
      <div class="meth-encart" data-ton="attention" role="alert">
        <Show
          when={p.autre}
          fallback={
            <p>
              <strong>Elle a été retirée pendant que tu écrivais.</strong> Ta saisie est toujours là ; l'enregistrer la recrée.
            </p>
          }
        >
          {(autre) => (
            <>
              <p>
                <strong>{neuve ? "Une méthode de ce nom existe déjà." : "Elle a changé pendant que tu écrivais."}</strong> Rien n'est enregistré, et ta saisie est
                toujours là.
                <Show when={different().length > 0}> Ce qui diffère : {enListe(different())}.</Show>
              </p>
              <Show when={different().includes("le texte")}>
                <p class="meth-aide">En rouge, ce que tu enlèverais de l'autre ; en vert, ce que tu y mettrais.</p>
                <Difference avant={autre().texte} apres={b().texte} />
              </Show>
            </>
          )}
        </Show>
        <Show
          when={p.autre?.aRelire && p.autre}
          fallback={
            <span class="meth-gestes">
              <button class="court primary" onClick={() => garderLaMienne(p.autre)}>
                Garder la mienne
              </button>
              <Show when={p.autre}>
                {(autre) => (
                  <button class="court" onClick={() => (garder(""), props.onVoir(autre()))}>
                    Prendre l'autre
                  </button>
                )}
              </Show>
            </span>
          }
        >
          {/* L'enregistrer accepterait aussi ses fichiers, que personne n'a lus. */}
          {(autre) => (
            <>
              <p>Elle a été changée sans passer par Binome : relis-la d'abord. Ce que tu as écrit t'attend dans « Modifier ».</p>
              <button class="court primary" onClick={() => props.onVoir(autre())}>
                La relire
              </button>
            </>
          )}
        </Show>
      </div>
    );
  }
}

/** Les lignes inchangées montrées autour de ce qui diffère. */
const CONTEXTE = 2;

/** Ce qui diffère entre deux textes, ligne par ligne. */
function Difference(props: { avant: string; apres: string }) {
  const vues = () => {
    const [avant, apres] = [lignes(props.avant), lignes(props.apres)];
    return rangees(avant, apres, blocs(avant, apres), CONTEXTE, new Set()).filter((r) => r.t !== "bloc");
  };
  return (
    <div class="diff-lignes meth-diff" tabindex="0" role="region" aria-label="Ce qui diffère">
      <For each={vues()}>
        {(r) =>
          r.t === "pli" ? (
            <p class="muted">…</p>
          ) : (
            <div class={`diff-ligne ${r.t}`}>
              <span class="diff-signe" aria-label={{ egal: undefined, moins: "Dans l'autre", plus: "Dans la mienne" }[r.t]}>
                {{ egal: "", moins: "−", plus: "+" }[r.t]}
              </span>
              <span class="diff-texte">{r.texte}</span>
            </div>
          )
        }
      </For>
    </div>
  );
}
