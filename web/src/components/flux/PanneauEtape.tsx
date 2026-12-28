// Le panneau d'une étape (docs/flux.md § 3) : ses réglages, ce qui la suit (sans
// souris non plus), et de quoi l'essayer seule.

import { For, type JSX, Match, Show, Switch, createResource, createSignal } from "solid-js";

import { api } from "../../api";
import { reglerEtape, reglerFlux, relier, delier, renommerEtape } from "../../flux/ecrire";
import {
  type Fiche,
  LANGAGES,
  type Noeud,
  type Params,
  type Probleme,
  MORCEAUX,
  type Morceau,
  SORTES,
  type Sorte,
  FAMILLES,
  ajouterRecette,
  autresRecettes,
  estDuCode,
  champsDe,
  entreeDe,
  libelleSortie,
  listerFlux,
  sorties,
  testsDe,
} from "../../flux/modele";
import { peutRelier } from "../../flux/trace";
import type { AgentNomme } from "../../notifier";
import { DEPART_PROGRAMME } from "../../rust";
import type { ProjectSync } from "../../sync";
import { Choix } from "../Champs";
import { CratesDuModule } from "../CratesRust";
import { OptionSelect } from "../HarnessSection";
import Icone from "../Icone";
import EssaiEtape from "./EssaiEtape";
import { Case, ChoixElement, ChoixSujet, Declencheurs, Gabarit, ListeChamps, ListeTests, Reglage } from "./reglages";
import { tr, trn } from "../../langues/langue";

const JETABLE = "\u0000jetable";

/** L'en-tête d'un panneau de l'éditeur. */
export function TetePanneau(props: { titre: string; aide?: string; onFermer: () => void; children?: JSX.Element }) {
  return (
    <header class="flux-panneau-tete">
      <span class="flux-panneau-titre">
        <strong>{props.titre}</strong>
        <Show when={props.aide}>
          <span class="muted small">{props.aide}</span>
        </Show>
      </span>
      {props.children}
      <button class="icon" aria-label={tr("Fermer le panneau")} title={tr("Fermer")} onClick={props.onFermer}>
        <Icone nom="fermer" taille={16} />
      </button>
    </header>
  );
}

export default function PanneauEtape(props: {
  sync: ProjectSync;
  flux: Fiche;
  noeud: Noeud;
  problemes: Probleme[];
  agents: AgentNomme[];
  onFermer: () => void;
  onSupprimer: () => void;
  onChoisir: (id: string) => void;
  /** Pose une étape neuve à la suite de cette sortie. */
  onAjouter: (sortie: string, quoi: Sorte | Morceau) => void;
}) {
  const { sync } = props;
  const n = () => props.noeud;
  const p = () => n().params;
  const id = props.noeud.id;
  const est = (...l: Sorte[]) => l.includes(n().sorte);
  const texte = (cle: string) => {
    const v = p()[cle];
    return v === undefined || v === null ? "" : typeof v === "string" ? v : JSON.stringify(v, null, 2);
  };
  const [recettes] = createResource(
    () => (est("script") && !estDuCode(n())) || est("validation"),
    async () => {
      const t = await api.recettes.lister(sync.projectId).catch(() => null);
      return { ...t?.proposees, ...t?.recettes };
    },
  );
  const nomsDesRecettes = () => Object.keys(recettes() ?? {});
  /** Celles qu'une carte Aperçu peut montrer, et celles qui lancent des services. */
  const montrables = () => nomsDesRecettes().filter((r) => recettes()![r].serveur || recettes()![r].compose);
  const deServices = () => nomsDesRecettes().filter((r) => r !== "deployer" && recettes()![r].compose);
  const regler = (params: Params) =>
    sync.edit((d) => reglerEtape(d, props.flux.id, id, params), undefined, `${id}:${Object.keys(params).join()}`);
  const crates = () => (Array.isArray(p().crates) ? (p().crates as string[]) : []);
  const bascule = (l: string[], nom: string) => (l.includes(nom) ? l.filter((c) => c !== nom) : [...l, nom]);
  const siens = () => props.problemes.filter((x) => x.noeud === id);
  const [harness] = createResource(
    () => est("agent", "modele"),
    () => api.harnesses().catch(() => null),
  );
  const [roles] = createResource(
    () => est("agent"),
    () => api.settings().then((s) => s.roles, () => []),
  );
  const programme = () => harness()?.harnesses.find((h) => h.id === texte("harness"));
  const serveur = () => harness()?.localServers.find((s) => s.id === texte("serveur"));
  const programmes = () => (harness()?.harnesses ?? []).map((h) => ({ valeur: h.id, libelle: h.name }));

  const Texte = (t: { cle: string; nom: string; aide?: string; lignes?: number; placeholder?: string }) => (
    <Reglage nom={t.nom} aide={t.aide} problemes={siens()} champ={t.cle}>
      {(l) => (
        <Gabarit
          {...l}
          flux={props.flux}
          noeud={id}
          lignes={t.lignes}
          placeholder={t.placeholder}
          valeur={texte(t.cle)}
          onChange={(v) => regler({ [t.cle]: v })}
        />
      )}
    </Reglage>
  );
  const Modele = () => (
    <>
      <Reglage nom={tr("Modèle||IA")} problemes={siens()} champ="modele">
        {(l) => <OptionSelect {...l} label={tr("Modèle||IA")} harness={programme()} categorie="model" value={texte("modele") || null} onChange={(modele) => regler({ modele })} />}
      </Reglage>
      <Reglage nom={tr("Effort")}>
        {(l) => <OptionSelect {...l} label={tr("Effort")} harness={programme()} categorie="thought_level" value={texte("effort") || null} onChange={(effort) => regler({ effort })} />}
      </Reglage>
    </>
  );
  const Champs = (c: { nom: string; aide: string; ajouter: string }) => (
    <Reglage nom={c.nom} aide={c.aide} problemes={siens()} champ="champs">
      {() => <ListeChamps champs={champsDe(n())} ajouter={c.ajouter} onChange={(champs) => regler({ champs: champs.length > 0 ? champs : null })} />}
    </Reglage>
  );
  const Tests = (t: { nom: string; aide?: string; ajouter: string }) => (
    <Reglage nom={t.nom} aide={t.aide} problemes={siens()} champ="tests">
      {() => (
        <>
          <ListeTests flux={props.flux} noeud={id} tests={testsDe(n())} ajouter={t.ajouter} onChange={(tests) => regler({ tests: tests.length > 0 ? tests : null })} />
          <Show when={testsDe(n()).length > 1}>
            <Choix
              label={tr("Combien de tests doivent passer")}
              valeur={p().un_seul === true ? "un" : "tous"}
              options={[
                { valeur: "tous", libelle: tr("Tous doivent passer") },
                { valeur: "un", libelle: tr("Un seul suffit") },
              ]}
              onChange={(v) => regler({ un_seul: v === "un" })}
            />
          </Show>
        </>
      )}
    </Reglage>
  );
  const Minutes = (m: { aide: string }) => (
    <Reglage nom={tr("Temps au plus (minutes)")} aide={m.aide}>
      {(l) => (
        <input
          {...l}
          type="number"
          min={1}
          max={1440}
          placeholder={tr("par défaut")}
          value={typeof p().delai === "number" ? Math.max(1, Math.round((p().delai as number) / 60)) : ""}
          onChange={(e) => {
            const v = Math.round(Number(e.currentTarget.value));
            regler({ delai: v > 0 ? Math.min(1440, v) * 60 : null });
          }}
        />
      )}
    </Reglage>
  );

  /** Ce que lit une étape « Lire » : un seul des trois. */
  const [sorteLue, setSorteLue] = createSignal<string | null>(null);
  const source = () => sorteLue() ?? ["document", "fichier"].find((c) => c in p()) ?? "element";
  const cible = () => listerFlux(sync.state).find((f) => f.nom === texte("flux"));
  const entree = () => (typeof p().entree === "object" && p().entree !== null ? (p().entree as Params) : {});
  const nomDe = (vers: string) => props.flux.noeuds.find((x) => x.id === vers)?.nom ?? "";

  return (
    <aside class="flux-panneau" aria-label={n().nom ? tr("Réglages de {etape}", { etape: n().nom }) : tr("Réglages de l'étape")}>
      <TetePanneau titre={SORTES[n().sorte].nom} aide={SORTES[n().sorte].aide} onFermer={props.onFermer} />
      <div class="flux-panneau-corps">
        <For each={siens().filter((x) => !x.champ)}>{(x) => <p class={`small ${x.grave ? "error" : "flux-avis"}`}>{x.texte}</p>}</For>
        <Show when={!est("depart")}>
          <Reglage nom={tr("Nom de l'étape")} problemes={siens()} champ="nom">
            {(l) => (
              <input
                {...l}
                value={n().nom}
                onChange={(e) => sync.edit((d) => renommerEtape(d, props.flux.id, id, e.currentTarget.value.trim()), tr("étape renommée"))}
              />
            )}
          </Reglage>
        </Show>

        <Switch>
          <Match when={est("depart")}>
            <Reglage nom={tr("Ce que fait ce flux")} aide={tr("Les agents le lisent pour savoir quand l'appeler.")}>
              {(l) => (
                <textarea
                  {...l}
                  rows={2}
                  value={props.flux.description}
                  onInput={(e) => {
                    const v = e.currentTarget.value;
                    sync.edit((d) => reglerFlux(d, props.flux.id, "description", v), undefined, `${props.flux.id}:description`);
                  }}
                />
              )}
            </Reglage>
            <Champs nom={tr("Ce qu'il demande")} aide={tr("Rempli au lancement. Les étapes s'en servent.")} ajouter={tr("Ajouter un champ")} />
            <Reglage nom={tr("Ce qui le lance")} aide={tr("En plus du bouton « Lancer ».")} problemes={siens()} champ="declencheurs">
              {() => (
                <Declencheurs
                  flux={props.flux}
                  projetId={sync.projectId}
                  projet={sync.state}
                  agents={props.agents}
                  onChange={(declencheurs) => regler({ declencheurs: declencheurs.length > 0 ? declencheurs : null })}
                />
              )}
            </Reglage>
          </Match>

          <Match when={est("agent")}>
            <Reglage
              nom={tr("Qui")}
              aide={p().neuf === true ? tr("Il part sans rien savoir de la conversation, et disparaît ensuite.") : tr("Il garde la mémoire de la conversation.")}
              problemes={siens()}
              champ="agent"
            >
              {(l) => (
                <Choix
                  {...l}
                  valeur={p().neuf === true ? JETABLE : texte("agent")}
                  options={[
                    ...(texte("agent") || p().neuf === true ? [] : [{ valeur: "", libelle: tr("Choisis") }]),
                    ...props.agents.map((a) => ({ valeur: a.name, libelle: a.name })),
                    { valeur: JETABLE, libelle: tr("Un agent neuf, jetable") },
                  ]}
                  onChange={(v) =>
                    v === JETABLE
                      ? regler({ neuf: true, agent: texte("agent") || (props.agents[0]?.name ?? "") })
                      : regler({ neuf: null, copie: null, role: null, agent: v, harness: null, modele: null, effort: null })
                  }
                />
              )}
            </Reglage>
            <Show when={p().neuf === true}>
              <Case
                nom={tr("Dans sa propre copie des fichiers")}
                valeur={p().copie === true}
                onChange={(copie) => regler({ copie: copie || null })}
              />
              <Reglage nom={tr("Réglé comme")}>
                {(l) => (
                  <Choix
                    {...l}
                    valeur={texte("harness") ? "" : texte("agent")}
                    options={[...props.agents.map((a) => ({ valeur: a.name, libelle: a.name })), { valeur: "", libelle: tr("À choisir ci-dessous") }]}
                    onChange={(agent) =>
                      agent
                        ? regler({ agent, harness: null, modele: null, effort: null })
                        : regler({ agent: null, role: null, harness: programmes()[0]?.valeur ?? null })
                    }
                  />
                )}
              </Reglage>
              <Show when={texte("agent")}>
                <Reglage nom={tr("Rôle")} aide={tr("Le sien, ou un autre le temps de cette étape. Un rôle en lecture seule ne change rien au projet.")} problemes={siens()} champ="role">
                  {(l) => (
                    <Choix
                      {...l}
                      valeur={texte("role")}
                      options={[{ valeur: "", libelle: tr("Le sien") }, ...(roles() ?? []).map((r) => ({ valeur: r.name, libelle: r.name }))]}
                      onChange={(role) => regler({ role: role || null })}
                    />
                  )}
                </Reglage>
              </Show>
              <Show when={!texte("agent") || texte("harness")}>
                <Reglage nom={tr("Programme")}>
                  {(l) => (
                    <Choix
                      {...l}
                      valeur={texte("harness")}
                      options={[...(texte("harness") ? [] : [{ valeur: "", libelle: tr("Choisis") }]), ...programmes()]}
                      onChange={(h) => regler({ harness: h, modele: null, effort: null })}
                    />
                  )}
                </Reglage>
                <Modele />
              </Show>
            </Show>
            <Texte cle="consigne" nom={tr("Consigne")} lignes={6} placeholder={tr("Ce qu'il doit faire, et ce qu'il doit rendre")} />
            <Champs nom={tr("Réponse attendue")} aide={tr("Sans champ, sa réponse est un texte. Avec des champs, les étapes d'après lisent chacun.")} ajouter={tr("Demander un champ précis")} />
          </Match>

          <Match when={est("modele")}>
            <Reglage nom={tr("Qui répond")} problemes={siens()} champ={texte("harness") || texte("serveur") ? undefined : "modele"}>
              {(l) => (
                <Choix
                  {...l}
                  valeur={texte("serveur") ? `serveur:${texte("serveur")}` : texte("harness") ? `harness:${texte("harness")}` : ""}
                  options={[
                    ...(texte("harness") || texte("serveur") ? [] : [{ valeur: "", libelle: tr("Choisis") }]),
                    ...(harness()?.localServers ?? []).map((s) => ({ valeur: `serveur:${s.id}`, libelle: tr("{nom} (sur ton réseau)", { nom: s.name }) })),
                    ...programmes().map((h) => ({ valeur: `harness:${h.valeur}`, libelle: h.libelle })),
                  ]}
                  onChange={(v) => {
                    const [genre, qui] = [v.slice(0, v.indexOf(":")), v.slice(v.indexOf(":") + 1)];
                    const s = harness()?.localServers.find((x) => x.id === qui);
                    regler({ serveur: null, harness: null, effort: null, modele: genre === "serveur" ? (s?.models[0] ?? null) : null, [genre]: qui });
                  }}
                />
              )}
            </Reglage>
            <Show when={texte("harness")}>
              <Modele />
            </Show>
            <Show when={serveur()}>
              {(s) => (
                <Reglage nom={tr("Modèle||IA")}>
                  {(l) => <Choix {...l} valeur={texte("modele")} options={s().models.map((m) => ({ valeur: m, libelle: m }))} onChange={(modele) => regler({ modele })} />}
                </Reglage>
              )}
            </Show>
            <Texte cle="consigne" nom={tr("Rôle")} lignes={2} placeholder={tr("Tu résumes en trois lignes.")} />
            <Texte cle="texte" nom={tr("Ce qu'il lit")} lignes={5} placeholder="{{ precedent }}" />
            <Champs nom={tr("Réponse attendue")} aide={tr("Sans champ, sa réponse est un texte.")} ajouter={tr("Demander un champ précis")} />
          </Match>

          <Match when={est("script")}>
            <Reglage nom={tr("Langage")} problemes={siens()} champ="langage">
              {(l) => <Choix {...l} valeur={texte("langage") || "shell"} options={LANGAGES} onChange={(langage) => regler({ langage, crates: null, ...(langage === "rust" && !texte("code") ? { code: DEPART_PROGRAMME } : {}) })} />}
            </Reglage>
            <Show when={texte("langage") === "image" || texte("langage") === "services"}>
              <Reglage
                nom={tr("Services")}
                aide={
                  texte("langage") === "image"
                    ? tr("Les images se fabriquent, rien ne se lance. Tu acceptes d'abord ce que le fichier Compose demande.")
                    : tr("Les services se lancent sur ce PC et restent en marche. L'étape rend « recette », « adresse » et « services ». Tu acceptes d'abord ce que le fichier Compose demande.")
                }
                problemes={siens()}
                champ="code"
              >
                {(l) => (
                  <Choix
                    {...l}
                    valeur={texte("code").trim()}
                    options={[
                      { valeur: "", libelle: tr("Ceux du projet") },
                      ...[...new Set([...deServices(), texte("code").trim()])].filter(Boolean).map((r) => ({ valeur: r, libelle: r })),
                    ]}
                    onChange={(code) => regler({ code: code || null })}
                  />
                )}
              </Reglage>
            </Show>
            <Show when={texte("langage") !== "image" && texte("langage") !== "services"}>
              <Show
                when={texte("langage") !== "recette"}
                fallback={
                  <Reglage
                    nom={tr("Recettes, une par ligne")}
                    aide={tr("Celles de l'aperçu, dans l'ordre. L'étape échoue à la première qui échoue. « tester? » : seulement si le projet l'a.")}
                    problemes={siens()}
                    champ="code"
                  >
                    {(l) => (
                      <>
                        <textarea
                          {...l}
                          class="mono flux-code"
                          rows={4}
                          spellcheck={false}
                          // pas-un-texte : nom de recette
                          placeholder="tester"
                          value={texte("code")}
                          onInput={(e) => regler({ code: e.currentTarget.value })}
                        />
                        <Show when={autresRecettes(texte("code"), nomsDesRecettes()).length > 0}>
                          <span class="flux-puces" role="group" aria-label={tr("Ajouter une recette du projet")}>
                            <For each={autresRecettes(texte("code"), nomsDesRecettes())}>
                              {(nom) => (
                                <button type="button" class="puce" onClick={() => regler({ code: ajouterRecette(texte("code"), nom) })}>
                                  {nom}
                                </button>
                              )}
                            </For>
                          </span>
                        </Show>
                      </>
                    )}
                  </Reglage>
                }
              >
                <Reglage
                  nom={tr("Code")}
                  aide={
                    texte("langage") === "rust"
                      ? tr("Binome le compile dans un conteneur et le garde. Il ne voit que son entrée : ni fichiers, ni réseau.")
                      : tr("Il tourne dans le conteneur des agents. Ce qu'il écrit est sa réponse ; s'il finit en erreur, l'étape échoue.")
                  }
                  problemes={siens()}
                  champ="code"
                >
                  {(l) => (
                    <textarea
                      {...l}
                      class="mono flux-code"
                      rows={8}
                      spellcheck={false}
                      placeholder={tr("cargo test 2>&1")}
                      value={texte("code")}
                      onInput={(e) => regler({ code: e.currentTarget.value })}
                    />
                  )}
                </Reglage>
                <Show when={texte("langage") === "rust"}>
                  <CratesDuModule projet={sync.projectId} choisies={crates()} onBasculer={(nom) => regler({ crates: bascule(crates(), nom) })} />
                </Show>
                <Texte cle="entree" nom={tr("Ce qu'il reçoit (entrée standard)")} lignes={2} placeholder={tr("En JSON : entree, precedent, et ce qu'a donné chaque étape")} />
                <Show when={texte("langage") !== "rust"}>
                  <Reglage nom={tr("Dossier")} problemes={siens()} champ="dossier">
                    {(l) => <input {...l} class="mono" placeholder={tr("Le dossier du projet")} value={texte("dossier")} onInput={(e) => regler({ dossier: e.currentTarget.value })} />}
                  </Reglage>
                </Show>
              </Show>
            </Show>
          </Match>

          <Match when={est("condition")}>
            <Tests nom={tr("Le chemin « Oui » si")} ajouter={tr("Ajouter un test")} />
          </Match>

          <Match when={est("boucle")}>
            <Reglage nom={tr("Tours au plus")} problemes={siens()} champ="tours">
              {(l) => (
                <input
                  {...l}
                  type="number"
                  min={1}
                  max={1000}
                  placeholder={texte("liste") ? tr("toute la liste") : "10"}
                  value={typeof p().tours === "number" ? (p().tours as number) : ""}
                  onChange={(e) => {
                    const v = Math.round(Number(e.currentTarget.value));
                    regler({ tours: v > 0 ? Math.min(1000, v) : null });
                  }}
                />
              )}
            </Reglage>
            <Tests nom={tr("S'arrêter avant si")} ajouter={tr("Ajouter un test")} />
            <Texte cle="liste" nom={tr("Un tour pour chaque élément de")} aide={tr("Une liste. Laisse vide pour répéter la même chose.")} lignes={1} />
          </Match>

          <Match when={est("reunir")}>
            <p class="muted small">{tr("Relie ici plusieurs branches : la suite attend que toutes aient fini. Rien à régler.")}</p>
          </Match>

          <Match when={est("sous_flux")}>
            <Reglage nom={tr("Flux à lancer")} problemes={siens()} champ="flux">
              {(l) => (
                <Choix
                  {...l}
                  valeur={texte("flux")}
                  options={[
                    { valeur: "", libelle: tr("Choisis") },
                    ...listerFlux(sync.state).filter((f) => f.id !== props.flux.id).map((f) => ({ valeur: f.nom, libelle: f.nom })),
                  ]}
                  onChange={(flux) => regler({ flux, entree: null })}
                />
              )}
            </Reglage>
            <For each={entreeDe(cible() ?? props.flux).filter(() => cible())}>
              {(c) => (
                <Reglage nom={c.nom.replace(/_/g, " ")} aide={c.aide}>
                  {(l) => (
                    <Gabarit
                      {...l}
                      flux={props.flux}
                      noeud={id}
                      lignes={2}
                      valeur={String(entree()[c.nom] ?? "")}
                      onChange={(v) => regler({ entree: { ...entree(), [c.nom]: v } })}
                    />
                  )}
                </Reglage>
              )}
            </For>
          </Match>

          <Match when={est("saisie", "validation")}>
            <Texte
              cle="texte"
              nom={est("saisie") ? tr("Ta question") : tr("Ce que tu dois accepter ou refuser")}
              lignes={4}
              placeholder={est("saisie") ? tr("Une phrase au-dessus des champs") : "{{ precedent }}"}
            />
            <Show when={est("saisie")}>
              <Champs nom={tr("Champs à remplir")} aide={tr("Les étapes d'après lisent chacun.")} ajouter={tr("Ajouter un champ")} />
            </Show>
            <Show when={est("validation")}>
              <Texte
                cle="apercu"
                nom={tr("Aperçu à regarder")}
                aide={
                    montrables().length > 0
                      ? tr("Une recette en marche : {recettes}. Sa carte Aperçu est posée si elle manque. Vide : aucun.", { recettes: montrables().join(", ") })
                      : tr("Une recette en marche, comme « montrer ». Sa carte Aperçu est posée si elle manque. Vide : aucun.")
                  }
                lignes={1}
              />
            </Show>
            <Case
              nom={tr("La poser aussi sur le canevas")}
              aide={tr("Une carte apparaît sur le canevas principal, puis s'en va. La question est toujours dans la conversation.")}
              valeur={p().carte === true}
              onChange={(carte) => regler({ carte })}
            />
          </Match>

          <Match when={est("afficher")}>
            <Reglage nom={tr("Où écrire")} problemes={siens()} champ="element">
              {(l) => <ChoixElement {...l} projet={sync.state} valeur={texte("element")} vide={texte("modele") ? tr("Une carte neuve (modèle « {texte} »)", { texte: texte("modele") }) : tr("Une note que le flux pose")} onChange={(element) => regler({ element, titre: null })} />}
            </Reglage>
            <Show when={!texte("element")}>
              <Texte cle="titre" nom={tr("Titre")} lignes={1} />
            </Show>
            <Texte cle="texte" nom={tr("Texte")} lignes={5} placeholder="{{ precedent }}" />
            <Show when={texte("element")}>
              <Case nom={tr("Ajouter à la suite")} aide={tr("Sinon, le texte remplace l'ancien.")} valeur={p().ajouter === true} onChange={(ajouter) => regler({ ajouter })} />
            </Show>
          </Match>

          <Match when={est("lire")}>
            <Reglage nom={tr("Quoi")}>
              {(l) => (
                <Choix
                  {...l}
                  valeur={source()}
                  options={[
                    { valeur: "element", libelle: tr("Un élément du canevas") },
                    { valeur: "document", libelle: tr("Un document") },
                    { valeur: "fichier", libelle: tr("Un fichier du projet") },
                  ]}
                  onChange={(v) => {
                    setSorteLue(v);
                    regler({ element: null, document: null, fichier: null });
                  }}
                />
              )}
            </Reglage>
            <Reglage nom={source() === "element" ? tr("Élément") : source() === "document" ? tr("Document") : tr("Chemin du fichier")} problemes={siens()} champ="element">
              {(l) => (
                <Switch>
                  <Match when={source() === "element"}>
                    <ChoixElement {...l} projet={sync.state} valeur={texte("element")} onChange={(element) => regler({ element })} />
                  </Match>
                  <Match when={source() === "document"}>
                    <Choix
                      {...l}
                      valeur={texte("document")}
                      options={[
                        { valeur: "", libelle: tr("Choisis") },
                        ...Object.entries(sync.state.documents).map(([d, x]) => ({ valeur: d, libelle: x.title || tr("Sans titre") })),
                      ]}
                      onChange={(document) => regler({ document })}
                    />
                  </Match>
                  <Match when={source() === "fichier"}>
                    <input
                      {...l}
                      class="mono"
                      placeholder="docs/notes.md"
                      value={texte("fichier")}
                      onInput={(e) => regler({ fichier: e.currentTarget.value.trim() })}
                    />
                  </Match>
                </Switch>
              )}
            </Reglage>
          </Match>

          <Match when={est("publier")}>
            <Reglage nom={tr("Sujet")} aide={tr("Les cartes qui l'écoutent le reçoivent aussitôt.")} problemes={siens()} champ="sujet">
              {(l) => <ChoixSujet lien={l} projet={sync.state} valeur={texte("sujet")} onChange={(sujet) => regler({ sujet })} />}
            </Reglage>
            <Texte cle="donnees" nom={tr("Données")} lignes={3} placeholder="{{ precedent }}" />
            <Reglage nom={tr("Pour qui")}>
              {(l) => (
                <Choix
                  {...l}
                  valeur={texte("portee") || "projet"}
                  options={[
                    { valeur: "projet", libelle: tr("Toutes les cartes du projet") },
                    ...Object.entries(sync.state.canvases).map(([c, x]) => ({ valeur: c, libelle: tr("Celles de « {canevas} »", { canevas: x.name || tr("Sans nom") }) })),
                  ]}
                  onChange={(portee) => regler({ portee })}
                />
              )}
            </Reglage>
          </Match>

          <Match when={est("resultat")}>
            <Texte cle="valeur" nom={tr("Ce que rend le flux")} lignes={4} placeholder={tr("La réponse de l'étape d'avant")} />
            <Case
              nom={tr("Le flux refuse")}
              aide={tr("Bloque l'envoi de code, ou renvoie l'agent au travail avec ce texte.")}
              valeur={p().refus === true}
              onChange={(refus) => regler({ refus })}
            />
          </Match>
        </Switch>

        <Show when={est("agent", "modele", "script")}>
          <details class="flux-plus">
            <summary>{tr("Temps et nouveaux essais")}</summary>
            <Minutes aide={tr("Au-delà, l'étape échoue. Par défaut : le réglage du projet.")} />
            <Reglage nom={tr("Essais en cas d'échec")}>
              {(l) => (
                <Choix
                  {...l}
                  valeur={String(p().essais ?? 1)}
                  options={[1, 2, 3, 5, 10].map((x) => ({ valeur: String(x), libelle: trn(x, "Un seul", "{n} au plus") }))}
                  onChange={(v) => regler({ essais: v === "1" ? null : Number(v) })}
                />
              )}
            </Reglage>
          </details>
        </Show>
        <Show when={est("saisie", "validation", "sous_flux")}>
          <details class="flux-plus">
            <summary>{tr("Temps")}</summary>
            <Minutes aide={tr("Au-delà, l'étape échoue. Vide : elle attend.")} />
          </details>
        </Show>

        <Show when={sorties(n().sorte).length > 0}>
          <section class="flux-suite" aria-label={tr("Ensuite")}>
            <h4>{tr("La suite")}</h4>
            <For each={sorties(n().sorte)}>
              {(sortie) => (
                <div class="flux-reglage">
                  <span class="muted small">{libelleSortie(sortie)}</span>
                  <For each={props.flux.liens.filter((l) => l.de === id && l.sortie === sortie)}>
                    {(l) => (
                      <span class="flux-rangee">
                        <button class="petit flux-vers" onClick={() => props.onChoisir(l.vers)}>
                          {nomDe(l.vers)}
                        </button>
                        <button
                          class="icon"
                          aria-label={tr("Délier {etape}", { etape: nomDe(l.vers) })}
                          title={tr("Délier")}
                          onClick={() => sync.edit((d) => delier(d, props.flux.id, l.id), tr("étapes déliées"))}
                        >
                          <Icone nom="fermer" taille={14} />
                        </button>
                      </span>
                    )}
                  </For>
                  <select
                    aria-label={tr("Relier « {sortie} »", { sortie: libelleSortie(sortie) })}
                    onChange={(e) => {
                      const v = e.currentTarget.value;
                      e.currentTarget.value = "";
                      const morceau = MORCEAUX.find((m) => m.titre === v);
                      if (morceau || v in SORTES) props.onAjouter(sortie, morceau ?? (v as Sorte));
                      else sync.edit((d) => relier(d, props.flux.id, id, sortie, v), tr("étapes reliées"));
                    }}
                  >
                    <option value="">{tr("Relier à…")}</option>
                    <optgroup label={tr("Une étape du flux")}>
                      <For each={props.flux.noeuds.filter((x) => peutRelier(n(), x))}>{(x) => <option value={x.id}>{x.nom}</option>}</For>
                    </optgroup>
                    <optgroup label={tr("Une nouvelle étape")}>
                      <For each={FAMILLES.flatMap((f) => f.sortes)}>{(s) => <option value={s}>{SORTES[s].nom}</option>}</For>
                    </optgroup>
                    <optgroup label={tr("Du code à ton avis")}>
                      <For each={MORCEAUX}>{(m) => <option value={m.titre}>{m.titre}</option>}</For>
                    </optgroup>
                  </select>
                </div>
              )}
            </For>
          </section>
        </Show>

        <Show when={!est("depart", "reunir", "boucle", "resultat")}>
          <EssaiEtape sync={sync} flux={props.flux} noeud={n()} />
        </Show>
        <Show when={!est("depart")}>
          <button class="petit discret flux-retirer" onClick={props.onSupprimer}>
            <Icone nom="supprimer" taille={16} />
            {tr("Retirer cette étape")}
          </button>
        </Show>
      </div>
    </aside>
  );
}
