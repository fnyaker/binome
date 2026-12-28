// Les pièces du panneau d'une étape (docs/flux.md § 3) : un texte où citer des
// valeurs, une liste de champs, des tests, ce qui lance le flux.

import { For, Index, type JSX, Match, Show, Switch, createSignal, createUniqueId } from "solid-js";

import { libelleSujet, sujetsDuProjet } from "../../cartes/echanges";
import {
  type Champ,
  type Declencheur,
  type Fiche,
  JOURS,
  type Probleme,
  TESTS,
  type Test,
  attend,
  declencheursDe,
  valeurs,
} from "../../flux/modele";
import type { AgentNomme } from "../../notifier";
import type { ProjectJSON } from "../../schema";
import { Choix } from "../Champs";
import Icone from "../Icone";
import { Champ as Etiquette, type Lien } from "../Ligne";
import AdresseFlux from "./AdresseFlux";
import { region, tr } from "../../langues/langue";

/** Un sujet du bus : ceux des cartes du projet se proposent (docs/echanges.md). */
export function ChoixSujet(props: { lien?: Partial<Lien>; label?: string; projet: ProjectJSON; valeur: string; onChange: (sujet: string) => void }) {
  const liste = createUniqueId();
  return (
    <>
      <input
        {...props.lien}
        aria-label={props.label}
        class="mono"
        placeholder="projet/mon-sujet"
        list={liste}
        value={props.valeur}
        onInput={(e) => props.onChange(e.currentTarget.value)}
      />
      <datalist id={liste}>
        <For each={sujetsDuProjet(props.projet.elements)}>{(s) => <option value={s.sujet}>{libelleSujet(s)}</option>}</For>
      </datalist>
    </>
  );
}

/** Une valeur du panneau : son étiquette, une aide, et ce qui ne va pas. */
export function Reglage(props: {
  nom: string;
  aide?: string;
  problemes?: Probleme[];
  champ?: string;
  children: (l: Lien) => JSX.Element;
}) {
  const siens = () => (props.problemes ?? []).filter((p) => p.champ === props.champ);
  return (
    <div class="flux-reglage" classList={{ fautif: siens().some((p) => p.grave) }} data-champ={props.champ}>
      <Etiquette nom={props.nom}>{props.children}</Etiquette>
      <Show when={props.aide}>
        <p class="muted small">{props.aide}</p>
      </Show>
      <For each={siens()}>{(p) => <p class={`small ${p.grave ? "error" : "flux-avis"}`}>{p.texte}</p>}</For>
    </div>
  );
}

/** Une case et son texte. */
export function Case(props: { nom: string; aide?: string; valeur: boolean; onChange: (v: boolean) => void }) {
  return (
    <label class="flux-case">
      <input type="checkbox" checked={props.valeur} onChange={(e) => props.onChange(e.currentTarget.checked)} />
      <span>
        {props.nom}
        <Show when={props.aide}>
          <span class="muted small flux-case-aide">{props.aide}</span>
        </Show>
      </span>
    </label>
  );
}

/** Un texte où l'on insère ce qu'ont donné les étapes d'avant. */
export function Gabarit(
  props: Partial<Lien> & {
    flux: Fiche;
    noeud: string;
    valeur: string;
    lignes?: number;
    placeholder?: string;
    onChange: (v: string) => void;
  },
) {
  const [choix, setChoix] = createSignal(false);
  let champ!: HTMLTextAreaElement;
  const inserer = (cite: string) => {
    const { selectionStart: a, selectionEnd: b, value } = champ;
    props.onChange(value.slice(0, a) + cite + value.slice(b));
    setChoix(false);
    queueMicrotask(() => {
      champ.focus();
      champ.setSelectionRange(a + cite.length, a + cite.length);
    });
  };
  return (
    <div class="flux-gabarit">
      <textarea
        ref={champ}
        id={props.id}
        rows={props.lignes ?? 3}
        placeholder={props.placeholder}
        value={props.valeur}
        onInput={(e) => props.onChange(e.currentTarget.value)}
      />
      <button type="button" class="petit discret flux-inserer" aria-expanded={choix() ? "true" : "false"} onClick={() => setChoix(!choix())}>
        <Icone nom="plus" taille={14} />
        {tr("Insérer une valeur")}
      </button>
      <Show when={choix()}>
        <div class="flux-valeurs" role="group" aria-label={tr("Valeurs à insérer")}>
          <For each={valeurs(props.flux, props.noeud)}>
            {(g) => (
              <>
                <span class="etiquette">{g.titre}</span>
                <span class="flux-puces">
                  <For each={g.valeurs}>
                    {(v) => (
                      <button type="button" class="puce" title={v.cite} onClick={() => inserer(v.cite)}>
                        {v.libelle}
                      </button>
                    )}
                  </For>
                </span>
              </>
            )}
          </For>
        </div>
      </Show>
    </div>
  );
}

const TYPES: { valeur: string; libelle: string }[] = [
  { valeur: "texte", libelle: tr("Texte court") },
  { valeur: "texte_long", libelle: tr("Texte long") },
  { valeur: "nombre", libelle: tr("Nombre") },
  { valeur: "case", libelle: tr("Oui ou non") },
  { valeur: "choix", libelle: tr("Choix") },
  { valeur: "liste", libelle: tr("Liste") },
  { valeur: "json", libelle: tr("JSON") },
];

const remplace = <T,>(l: T[], i: number, v: T): T[] => l.map((x, j) => (j === i ? v : x));
const sans = <T,>(l: T[], i: number): T[] => l.filter((_, j) => j !== i);

function Retirer(props: { nom: string; onClick: () => void }) {
  return (
    <button type="button" class="icon" aria-label={props.nom} title={props.nom} onClick={props.onClick}>
      <Icone nom="fermer" taille={14} />
    </button>
  );
}

/** Les champs que le flux demande, ou qu'un agent doit rendre. */
export function ListeChamps(props: { champs: Champ[]; ajouter: string; onChange: (l: Champ[]) => void }) {
  const changer = (i: number, c: Partial<Champ>) => {
    const suivant: Champ = { ...props.champs[i], ...c };
    if (suivant.type !== "choix") delete suivant.choix;
    if (!suivant.facultatif) delete suivant.facultatif;
    if (!suivant.aide) delete suivant.aide;
    props.onChange(remplace(props.champs, i, suivant));
  };
  return (
    <div class="flux-liste">
      <Index each={props.champs}>
        {(c, i) => (
          <div class="flux-champ" role="group" aria-label={tr("Champ {nom}", { nom: c().nom || i + 1 })}>
            <div class="flux-rangee">
              <input
                aria-label={tr("Nom du champ")}
                placeholder={tr("nom")}
                value={c().nom}
                onInput={(e) => changer(i, { nom: e.currentTarget.value.replace(/\s/g, "_") })}
              />
              <Choix label={tr("Type du champ")} valeur={c().type ?? "texte"} options={TYPES} onChange={(type) => changer(i, { type: type as Champ["type"] })} />
              <Retirer nom={tr("Retirer le champ {nom}", { nom: c().nom })} onClick={() => props.onChange(sans(props.champs, i))} />
            </div>
            <Show when={c().type === "choix"}>
              <textarea
                aria-label={tr("Choix possibles")}
                rows={2}
                placeholder={tr("Un choix par ligne")}
                value={(c().choix ?? []).join("\n")}
                onInput={(e) => changer(i, { choix: e.currentTarget.value.split("\n") })}
              />
            </Show>
            <div class="flux-rangee">
              <input
                aria-label={tr("Aide du champ")}
                placeholder={tr("Une aide (facultative)")}
                value={c().aide ?? ""}
                onInput={(e) => changer(i, { aide: e.currentTarget.value })}
              />
              <label class="flux-case small">
                <input type="checkbox" checked={c().facultatif === true} onChange={(e) => changer(i, { facultatif: e.currentTarget.checked })} />
                {tr("Facultatif")}
              </label>
            </div>
          </div>
        )}
      </Index>
      <button type="button" class="petit" onClick={() => props.onChange([...props.champs, { nom: "", type: "texte" }])}>
        <Icone nom="plus" taille={14} />
        {props.ajouter}
      </button>
    </div>
  );
}

/** Des tests : une valeur, une comparaison, ce qui est attendu. */
export function ListeTests(props: { flux: Fiche; noeud: string; tests: Test[]; ajouter: string; onChange: (l: Test[]) => void }) {
  const changer = (i: number, t: Partial<Test>) => props.onChange(remplace(props.tests, i, { ...props.tests[i], ...t }));
  return (
    <div class="flux-liste">
      <Index each={props.tests}>
        {(t, i) => (
          <div class="flux-champ" role="group" aria-label={tr("Test {rang}", { rang: i + 1 })}>
            <Gabarit
              flux={props.flux}
              noeud={props.noeud}
              lignes={1}
              placeholder={tr("La réponse d'avant")}
              valeur={t().valeur ?? ""}
              onChange={(valeur) => changer(i, { valeur })}
            />
            <div class="flux-rangee">
              <Choix label={tr("Comparaison")} valeur={t().test} options={TESTS} onChange={(test) => changer(i, { test })} />
              <Show when={attend(t().test)}>
                <input
                  aria-label={tr("Valeur attendue")}
                  placeholder={tr("valeur")}
                  value={String(t().attendu ?? "")}
                  onInput={(e) => changer(i, { attendu: e.currentTarget.value })}
                />
              </Show>
              <Retirer nom={tr("Retirer le test {rang}", { rang: i + 1 })} onClick={() => props.onChange(sans(props.tests, i))} />
            </div>
          </div>
        )}
      </Index>
      <button type="button" class="petit" onClick={() => props.onChange([...props.tests, { valeur: "", test: "contient", attendu: "" }])}>
        <Icone nom="plus" taille={14} />
        {props.ajouter}
      </button>
    </div>
  );
}

/** Un élément du canevas à choisir par son titre. */
export function ChoixElement(props: Partial<Lien> & { label?: string; projet: ProjectJSON; valeur: string; vide?: string; onChange: (id: string) => void }) {
  const options = () => [
    { valeur: "", libelle: props.vide ?? tr("Choisis") },
    ...Object.entries(props.projet.elements)
      .filter(([, e]) => e.kind !== "portal")
      .map(([id]) => ({ valeur: id, libelle: titreElement(props.projet, id) }))
      .sort((a, b) => a.libelle.localeCompare(b.libelle, region())),
  ];
  return <Choix {...props} options={options()} onChange={props.onChange} />;
}

export function titreElement(projet: ProjectJSON, id: string): string {
  const e = projet.elements[id];
  if (!e) return tr("élément supprimé");
  const titre = e.text.trim().split("\n")[0].trim().slice(0, 60);
  return titre || (e.kind === "carte" ? tr("Carte sans titre") : tr("Note vide"));
}

const GENRES: { valeur: Declencheur["genre"]; libelle: string; aide: string }[] = [
  { valeur: "commande", libelle: tr("Une commande dans la conversation"), aide: tr("Tape son nom après « / », puis ce qu'il demande.") },
  { valeur: "outil", libelle: tr("Un agent qui l'appelle"), aide: tr("Les agents le voient comme un de leurs outils.") },
  { valeur: "fin_de_tour", libelle: tr("Un agent finit de répondre"), aide: tr("Un résultat qui refuse renvoie l'agent au travail, avec ce texte.") },
  { valeur: "avant_push", libelle: tr("Du code va partir vers un dépôt distant"), aide: tr("Un résultat qui refuse bloque l'envoi.") },
  { valeur: "version_montree", libelle: tr("Un agent montre une version"), aide: tr("Il travaille pendant que tu regardes, et s'arrête si tu la rejettes. Un résultat qui refuse revient à l'agent.") },
  { valeur: "apres_commit", libelle: tr("Un commit vient d'être fait"), aide: tr("Depuis Binome, par un agent ou dans un terminal.") },
  { valeur: "appel_exterieur", libelle: tr("Un appel depuis l'extérieur"), aide: tr("Un autre logiciel appelle l'adresse secrète du flux.") },
  { valeur: "minuteur", libelle: tr("Une heure, ou un rythme"), aide: tr("Tant que Binome est ouvert.") },
  { valeur: "evenement", libelle: tr("Un événement d'une carte"), aide: tr("Un sujet que des cartes publient.") },
  { valeur: "element", libelle: tr("Un élément du canevas change"), aide: tr("Ce que le flux écrit lui-même ne le relance pas.") },
  { valeur: "fichier", libelle: tr("Un fichier du projet change"), aide: tr("Par exemple src/**/*.rs") },
];
/** Un second du même genre ne dirait rien de plus. */
const SEULS = ["commande", "outil", "avant_push", "version_montree", "apres_commit", "appel_exterieur"];
const neuf = (genre: Declencheur["genre"]): Declencheur =>
  ({
    fin_de_tour: { genre, agent: "", renvois: 2 },
    minuteur: { genre, heure: "08:00", jours: [1, 2, 3, 4, 5] },
    evenement: { genre, sujet: "" },
    element: { genre, element: "" },
    fichier: { genre, motif: "" },
  })[genre as string] as Declencheur | undefined ?? ({ genre } as Declencheur);

/** Ce qui lance le flux, en plus du bouton « Lancer ». */
export function Declencheurs(props: { flux: Fiche; projetId: string; projet: ProjectJSON; agents: AgentNomme[]; onChange: (l: Declencheur[]) => void }) {
  const liste = () => declencheursDe(props.flux);
  const changer = (i: number, d: Record<string, unknown>) => props.onChange(remplace(liste(), i, { ...liste()[i], ...d } as Declencheur));
  const restants = () => GENRES.filter((g) => !SEULS.includes(g.valeur) || !liste().some((d) => d.genre === g.valeur));
  return (
    <div class="flux-liste">
      <Index each={liste()}>
        {(d, i) => {
          const de = <G extends Declencheur["genre"]>(g: G) => d().genre === g && (d() as Extract<Declencheur, { genre: G }>);
          const genre = () => GENRES.find((g) => g.valeur === d().genre);
          return (
            <div class="flux-champ" role="group" aria-label={genre()?.libelle ?? d().genre}>
              <div class="flux-rangee">
                <strong class="small">{genre()?.libelle ?? tr("Déclencheur inconnu")}</strong>
                <Retirer nom={tr("Retirer ce déclencheur")} onClick={() => props.onChange(sans(liste(), i))} />
              </div>
              <p class="muted small">{genre()?.aide}</p>
              <Switch>
                <Match when={de("fin_de_tour")}>
                  {(x) => (
                    <>
                      <Choix
                        label={tr("Agent dont on relit la réponse")}
                        valeur={x().agent ?? ""}
                        options={[{ valeur: "", libelle: tr("N'importe quel agent") }, ...props.agents.map((a) => ({ valeur: a.name, libelle: a.name }))]}
                        onChange={(agent) => changer(i, { agent })}
                      />
                      <label class="flux-rangee small">
                        {tr("Renvois au plus")}
                        <input
                          type="number"
                          min={0}
                          max={10}
                          value={x().renvois ?? 2}
                          onChange={(e) => changer(i, { renvois: Math.min(10, Math.max(0, Math.round(Number(e.currentTarget.value) || 0))) })}
                        />
                      </label>
                    </>
                  )}
                </Match>
                <Match when={de("minuteur")}>
                  {(x) => (
                    <>
                      <div class="flux-rangee">
                        <Choix
                          label={tr("Rythme")}
                          valeur={x().heure === undefined ? "minutes" : "heure"}
                          options={[
                            { valeur: "heure", libelle: tr("À une heure") },
                            { valeur: "minutes", libelle: tr("Toutes les||N minutes") },
                          ]}
                          onChange={(r) =>
                            props.onChange(remplace(liste(), i, r === "heure" ? neuf("minuteur") : { genre: "minuteur", minutes: 30 }))
                          }
                        />
                        <Show
                          when={x().heure !== undefined}
                          fallback={
                            <>
                              <input
                                type="number"
                                aria-label={tr("Minutes")}
                                min={1}
                                value={x().minutes ?? 30}
                                onChange={(e) => changer(i, { minutes: Math.max(1, Math.round(Number(e.currentTarget.value) || 1)) })}
                              />
                              <span class="small">{tr("minutes")}</span>
                            </>
                          }
                        >
                          <input type="time" aria-label={tr("Heure")} value={x().heure} onChange={(e) => changer(i, { heure: e.currentTarget.value })} />
                        </Show>
                      </div>
                      <Show when={x().heure !== undefined}>
                        <span class="flux-puces" role="group" aria-label={tr("Jours")}>
                          <For each={JOURS}>
                            {(jour, j) => {
                              const n = j() + 1;
                              const pris = () => (x().jours ?? []).includes(n);
                              return (
                                <button
                                  type="button"
                                  class="puce"
                                  aria-label={jour}
                                  aria-pressed={pris() ? "true" : "false"}
                                  onClick={() => changer(i, { jours: pris() ? x().jours!.filter((k) => k !== n) : [...(x().jours ?? []), n].sort() })}
                                >
                                  {jour.slice(0, 3)}
                                </button>
                              );
                            }}
                          </For>
                        </span>
                      </Show>
                    </>
                  )}
                </Match>
                <Match when={de("appel_exterieur")}>
                  <AdresseFlux projet={props.projetId} flux={props.flux.id} />
                </Match>
                <Match when={de("evenement")}>
                  {(x) => <ChoixSujet label={tr("Sujet")} projet={props.projet} valeur={x().sujet} onChange={(sujet) => changer(i, { sujet })} />}
                </Match>
                <Match when={de("element")}>
                  {(x) => <ChoixElement label={tr("Élément surveillé")} projet={props.projet} valeur={x().element} onChange={(element) => changer(i, { element })} />}
                </Match>
                <Match when={de("fichier")}>
                  {(x) => (
                    // pas-un-texte : un motif de fichiers
                    <input aria-label={tr("Fichiers surveillés")} class="mono" placeholder="src/**/*.rs" value={x().motif} onInput={(e) => changer(i, { motif: e.currentTarget.value })} />
                  )}
                </Match>
              </Switch>
            </div>
          );
        }}
      </Index>
      <Choix
        label={tr("Ajouter un déclencheur")}
        valeur=""
        options={[{ valeur: "", libelle: tr("Ajouter un déclencheur…") }, ...restants()]}
        onChange={(g) => g && props.onChange([...liste(), neuf(g as Declencheur["genre"])])}
      />
    </div>
  );
}
