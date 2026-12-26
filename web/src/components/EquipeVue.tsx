// La carte Équipe (docs/couts.md) : qui a créé qui, ce que chacun fait et
// coûte ; à côté, les budgets, les coûts par modèle et ce qui reste des
// abonnements. Les calculs et les mots sont dans equipe.ts.

import { type JSX, For, Index, Match, Show, Switch, createMemo, createResource, createSignal, onCleanup } from "solid-js";

import { type ProjectAgent, actorColor, api, localActor } from "../api";
import { enCeMoment } from "../activite";
import { errorText } from "../dossiers";
import {
  type EtatBudget,
  type Groupe,
  type Periode,
  PERIODES,
  coutDe,
  jetons,
  jetonsDe,
  nomLimite,
  parAgent,
  parModele,
  partDuBudget,
  phraseBudget,
  quandRepart,
  rangs,
  temps,
} from "../equipe";
import { liaisonDe } from "../liaisonCode";
import { compter } from "../mots";
import { ilYA } from "../quand";
import { type Reserve, suivreReserves } from "../reserves";
import type { ProjectSync } from "../sync";
import ActionsCarte, { type PropsActions } from "./ActionsCarte";
import { Choix, Confirmer } from "./Champs";
import Icone from "./Icone";
import { BoutonPause, RepriseAgent } from "./RepriseAgent";
import "../code.css";
import "../equipe.css";

type Onglet = "agents" | "couts";
const ONGLETS = [
  { id: "agents", libelle: "Agents", icone: "equipe" },
  { id: "couts", libelle: "Coûts", icone: "tableau" },
] as const;
const CHOIX = PERIODES.map((p) => ({ valeur: p.valeur, libelle: p.libelle }));

export default function EquipeVue(
  props: PropsActions & {
    sync: ProjectSync;
    id: string;
    agents: ProjectAgent[];
    entete: (actions: JSX.Element) => JSX.Element;
  },
) {
  const { sync } = props;
  const [onglet, setOnglet] = createSignal<Onglet>("agents");
  const [periode, setPeriode] = createSignal<Periode>("month");
  const [couts, { refetch }] = createResource(periode, (p) => api.couts(sync.projectId, p));
  const [decouverte] = createResource(() => api.harnesses().catch(() => null));
  const nomHarness = (id: string) => decouverte.latest?.harnesses.find((h) => h.id === id)?.name ?? id;
  // « Repart dans 12 min » avance tout seul.
  const [heure, setHeure] = createSignal(Date.now());
  const horloge = setInterval(() => setHeure(Date.now()), 30_000);
  onCleanup(() => clearInterval(horloge));
  onCleanup(
    sync.surCouts(() => {
      setHeure(Date.now());
      void refetch();
    }),
  );

  /** Les derniers coûts lus ; un échec garde ceux d'avant. */
  const lus = createMemo<Awaited<ReturnType<typeof api.couts>> | undefined>((avant) => (couts.error ? avant : (couts.latest ?? avant)));
  const parId = createMemo(() => new Map(parAgent(lus()?.lignes ?? []).map((g) => [g.cle, g.somme])));
  const dit = () => PERIODES.find((p) => p.valeur === periode())!.dit;
  const activite = createMemo(() => new Map(enCeMoment(props.agents, sync.chat()).map((a) => [a.id, a])));
  const [refus, setRefus] = createSignal<{ agent: string; texte: string } | null>(null);
  const tuer = async (agent: string) => {
    setRefus(null);
    try {
      await api.tuerSousAgent(sync.projectId, agent, localActor().name);
    } catch (e) {
      setRefus({ agent, texte: errorText(e) });
    }
  };

  const reserves = suivreReserves(sync);
  const liberer = async (r: Reserve) => {
    setRefus(null);
    try {
      await reserves.liberer(r);
    } catch (e) {
      setRefus({ agent: r.agent, texte: errorText(e) });
    }
  };

  const Agent = (p: { rang: ReturnType<typeof rangs>[number] }) => {
    const a = () => p.rang.agent;
    const fait = () => activite().get(a().id);
    return (
      <li class="equipe-agent" classList={{ sous: p.rang.sous }} data-agent={a().name} data-state={fait()?.etat}>
        <span class="dot agent" aria-hidden="true" style={{ background: actorColor(a().id) }} />
        <div class="equipe-qui">
          <strong>{a().name}</strong>
          <span class="muted small">{[nomHarness(a().harness), a().model].filter(Boolean).join(" · ")}</span>
          {/* En pause et sans travail, la ligne d'après le dit en entier. */}
          <Show when={!fait()?.pause || fait()?.actif}>
            <span class="equipe-etat small">{fait()?.quoi}</span>
          </Show>
          <RepriseAgent projectId={sync.projectId} agentId={a().id} nom={a().name} chat={sync.chat()} sansBouton />
          <For each={reserves.liste().filter((r) => r.agent === a().id)}>
            {(r) => (
              <span class="equipe-reserve small">
                <Icone nom="cadenas" taille={13} />
                <span>
                  <span class="mono">{r.chemin}</span>
                  {r.pourquoi && ` : ${r.pourquoi}`}
                </span>
                <Show when={!sync.readOnly()}>
                  <button class="link small" aria-label={`Libérer ${r.chemin}, réservé par ${r.nom}`} onClick={() => void liberer(r)}>
                    Libérer
                  </button>
                </Show>
              </span>
            )}
          </For>
          <Show when={refus()?.agent === a().id}>
            <span class="error small" role="alert">
              {refus()!.texte}
            </span>
          </Show>
        </div>
        <span class="equipe-cout mono" title={`Ce qu'il a coûté ${dit()}`}>
          <Show when={lus()}>{parId().has(a().id) ? coutDe(parId().get(a().id)!) : "rien"}</Show>
        </span>
        <span class="equipe-gestes">
          <Show when={!sync.readOnly()}>
            <BoutonPause projectId={sync.projectId} agentId={a().id} nom={a().name} pause={!!sync.chat().pauses[a().id]} />
            <Show when={a().spawnedBy}>
              <Confirmer nom="Arrêter" confirme="Arrêter pour de bon" titre={`Arrêter le sous-agent ${a().name}`} onOui={() => void tuer(a().id)} />
            </Show>
          </Show>
        </span>
      </li>
    );
  };

  const niveau = (portee: string) =>
    portee === "application" ? "Tous les projets" : portee === "projet" ? "Ce projet" : (props.agents.find((a) => a.id === portee)?.name ?? "Un agent retiré");

  const Jauge = (p: { nom: string; part: number; phrase: string; alerte: boolean; children?: JSX.Element }) => (
    <li class="equipe-mesure" data-alerte={p.alerte}>
      <strong>{p.nom}</strong>
      <span class="small">{p.phrase}</span>
      <span class="equipe-jauge" role="meter" aria-label={p.nom} aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(p.part)} aria-valuetext={p.phrase}>
        <span style={{ width: `${Math.min(100, p.part)}%` }} />
      </span>
      {p.children}
    </li>
  );
  const Budget = (p: { b: EtatBudget }) => (
    <Jauge
      nom={niveau(p.b.portee)}
      part={partDuBudget(p.b.budget, p.b.somme)}
      phrase={`${p.b.atteint ? "Atteint : " : ""}${phraseBudget(p.b.budget, p.b.somme)}`}
      alerte={p.b.atteint}
    />
  );

  const Repartition = (p: { titre: string; groupes: Groupe[] }) => {
    // Sans aucun coût connu, les jetons disent qui a le plus travaillé.
    const poids = (g: Groupe) => (p.groupes.some((x) => x.somme.cout > 0) ? g.somme.cout : jetonsDe(g.somme));
    const max = () => Math.max(...p.groupes.map(poids), 1);
    return (
      <section>
        <h4 class="etiquette">{p.titre}</h4>
        <ul class="equipe-liste">
          <Index each={p.groupes}>
            {(g) => (
              <li class="equipe-part">
                <strong>{g().nom}</strong>
                <span class="mono">{coutDe(g().somme)}</span>
                <span class="muted small" title={`${jetons(g().somme.entree)} lus, ${jetons(g().somme.sortie)} écrits, ${jetons(g().somme.cache)} repris du cache`}>
                  {`${g().somme.estimes > 0 ? "environ " : ""}${jetons(jetonsDe(g().somme))} jetons, ${temps(g().somme.dureeMs)} de travail, ${compter(g().somme.tours, "tour")}`}
                </span>
                <span class="equipe-barre" aria-hidden="true">
                  <span style={{ width: `${(poids(g()) / max()) * 100}%` }} />
                </span>
              </li>
            )}
          </Index>
        </ul>
      </section>
    );
  };

  const Couts = () => (
    <Show when={lus()} fallback={<p class="code-attente">Lecture des coûts…</p>}>
      {(c) => (
        <>
          <dl class="equipe-totaux">
            <div>
              <dt>Ce projet, {dit()}</dt>
              <dd class="mono">{coutDe(c().projet)}</dd>
            </div>
            <div>
              <dt>Tous les projets</dt>
              <dd class="mono">{coutDe(c().application)}</dd>
            </div>
          </dl>
          <Show when={c().application.cout > 0}>
            <p class="muted small equipe-note">Avec un abonnement, c'est l'équivalent au prix de l'API, pas une facture.</p>
          </Show>
          <section>
            <h4 class="etiquette">
              Budgets
              <button class="petit" onClick={() => liaisonDe(sync).regler("Budget")}>
                {c().budgets.length > 0 ? "Changer" : "Fixer un budget"}
              </button>
            </h4>
            <ul class="equipe-liste">
              <Index each={c().budgets} fallback={<li class="muted small">Aucun : tes agents dépensent sans limite.</li>}>
                {(b) => <Budget b={b()} />}
              </Index>
            </ul>
          </section>
          <section>
            <h4 class="etiquette">Abonnements</h4>
            <Index
              each={c().limites}
              fallback={<p class="muted small equipe-note">Rien d'annoncé. Claude Code et Codex disent ce qu'il reste après un premier message.</p>}
            >
              {(h) => (
                <ul class="equipe-liste" aria-label={nomHarness(h().harness)}>
                  <li class="muted small">
                    {nomHarness(h().harness)}, annoncé {ilYA(h().le, heure())}
                  </li>
                  <Index each={h().limites}>
                    {(l) => {
                      const part = () => l().utilise ?? (l().epuisee ? 100 : 0);
                      const phrase = () =>
                        [
                          l().epuisee ? "épuisée" : l().utilise === null ? "reste inconnu" : `${Math.floor(l().utilise!)} % utilisés`,
                          quandRepart(l().renouvelle, heure()),
                        ]
                          .filter(Boolean)
                          .join(", ");
                      return <Jauge nom={nomLimite(l())} part={part()} phrase={phrase()} alerte={l().epuisee || part() >= 90} />;
                    }}
                  </Index>
                </ul>
              )}
            </Index>
          </section>
          <Show when={c().lignes.length > 0} fallback={<p class="muted small equipe-note">Aucun tour compté {dit()}. Chaque réponse d'un agent s'ajoutera ici.</p>}>
            <Repartition titre="Par agent" groupes={parAgent(c().lignes)} />
            <Repartition titre="Par modèle" groupes={parModele(c().lignes, nomHarness)} />
          </Show>
        </>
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
        class="carte-corps code equipe"
        // Comme dans une carte ordinaire : la molette fait défiler, Ctrl et la molette zooment le canevas.
        ref={(el) => el.addEventListener("wheel", (e) => !e.ctrlKey && e.stopPropagation(), { passive: true })}
      >
        <div class="code-haut">
          <div class="code-onglets" role="tablist" aria-label="Équipe">
            {ONGLETS.map((o, i) => (
              <button
                role="tab"
                id={`${props.id}-${o.id}`}
                aria-selected={onglet() === o.id}
                tabindex={onglet() === o.id ? 0 : -1}
                onClick={() => setOnglet(o.id)}
                // Pas l'écoute de Solid : les flèches n'arrivent pas jusqu'à la page.
                on:keydown={(e: KeyboardEvent) => {
                  if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
                  const n = ONGLETS[1 - i].id;
                  setOnglet(n);
                  document.getElementById(`${props.id}-${n}`)?.focus();
                }}
              >
                <Icone nom={o.icone} taille={15} />
                {o.libelle}
              </button>
            ))}
          </div>
          <Choix label="Période des coûts" valeur={periode()} options={CHOIX} onChange={(v) => setPeriode(v as Periode)} />
        </div>
        <Show when={couts.error}>
          <p class="code-avis erreur" role="alert">
            <span>Les coûts ne se lisent pas : {errorText(couts.error)}</span>
            <button class="court" onClick={() => void refetch()}>
              Réessayer
            </button>
          </p>
        </Show>
        <div class="equipe-page" role="tabpanel" aria-labelledby={`${props.id}-${onglet()}`}>
          <Switch>
            <Match when={onglet() === "agents"}>
              <ul class="equipe-arbre" aria-label="Agents et sous-agents">
                <For each={rangs(props.agents).map((r) => r.agent.id)} fallback={<li class="vide">Aucun agent dans ce projet.</li>}>
                  {(id) => {
                    const rang = createMemo<ReturnType<typeof rangs>[number]>((avant) => rangs(props.agents).find((r) => r.agent.id === id) ?? avant!);
                    return <Agent rang={rang()} />;
                  }}
                </For>
              </ul>
            </Match>
            <Match when={onglet() === "couts"}>
              <Couts />
            </Match>
          </Switch>
        </div>
      </div>
    </>
  );
}
