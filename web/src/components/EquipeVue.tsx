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
  type Somme,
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
import { ilYA } from "../quand";
import { type Reserve, suivreReserves } from "../reserves";
import type { ProjectSync } from "../sync";
import ActionsCarte, { type PropsActions } from "./ActionsCarte";
import { Choix, Confirmer } from "./Champs";
import Icone from "./Icone";
import { BoutonPause, RepriseAgent } from "./RepriseAgent";
import "../code.css";
import "../equipe.css";
import { tr, trn } from "../langues/langue";

type Onglet = "agents" | "couts";
const ONGLETS = [
  { id: "agents", libelle: tr("Agents"), icone: "equipe" },
  { id: "couts", libelle: tr("Coûts"), icone: "tableau" },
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
                  <button class="link small" aria-label={tr("Libérer {chemin}, réservé par {nom}", { chemin: r.chemin, nom: r.nom })} onClick={() => void liberer(r)}>{tr("Libérer")}</button>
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
        <span class="equipe-cout mono" title={tr("Ce qu'il a coûté {periode}", { periode: dit() })}>
          <Show when={lus()}>{parId().has(a().id) ? coutDe(parId().get(a().id)!) : tr("rien")}</Show>
        </span>
        <span class="equipe-gestes">
          <Show when={!sync.readOnly()}>
            <BoutonPause projectId={sync.projectId} agentId={a().id} nom={a().name} pause={!!sync.chat().pauses[a().id]} />
            <Show when={a().spawnedBy}>
              <Confirmer nom={tr("Arrêter")} confirme={tr("Arrêter pour de bon")} titre={tr("Arrêter le sous-agent {name}", { name: a().name })} onOui={() => void tuer(a().id)} />
            </Show>
          </Show>
        </span>
      </li>
    );
  };

  const niveau = (portee: string) =>
    portee === "application" ? tr("Tous les projets") : portee === "projet" ? tr("Ce projet") : (props.agents.find((a) => a.id === portee)?.name ?? tr("Un agent retiré"));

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
      phrase={p.b.atteint ? tr("Atteint : {depense}", { depense: phraseBudget(p.b.budget, p.b.somme) }) : phraseBudget(p.b.budget, p.b.somme)}
      alerte={p.b.atteint}
    />
  );

  /** « environ 12 k jetons, 5 min de travail, 3 tours ». */
  const travail = (s: Somme) => {
    const valeurs = { jetons: jetons(jetonsDe(s)), temps: temps(s.dureeMs) };
    return s.estimes > 0
      ? trn(s.tours, "environ {jetons} jetons, {temps} de travail, {n} tour", "environ {jetons} jetons, {temps} de travail, {n} tours", valeurs)
      : trn(s.tours, "{jetons} jetons, {temps} de travail, {n} tour", "{jetons} jetons, {temps} de travail, {n} tours", valeurs);
  };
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
                <span class="muted small" title={tr("{lus} lus, {ecrits} écrits, {repris} repris du cache||jetons", { lus: jetons(g().somme.entree), ecrits: jetons(g().somme.sortie), repris: jetons(g().somme.cache) })}>
                  {travail(g().somme)}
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
    <Show when={lus()} fallback={<p class="code-attente">{tr("Lecture des coûts…")}</p>}>
      {(c) => (
        <>
          <dl class="equipe-totaux">
            <div>
              <dt>{tr("Ce projet, {periode}", { periode: dit() })}</dt>
              <dd class="mono">{coutDe(c().projet)}</dd>
            </div>
            <div>
              <dt>{tr("Tous les projets")}</dt>
              <dd class="mono">{coutDe(c().application)}</dd>
            </div>
          </dl>
          <Show when={c().application.cout > 0}>
            <p class="muted small equipe-note">{tr("Avec un abonnement, c'est l'équivalent au prix de l'API, pas une facture.")}</p>
          </Show>
          <section>
            <h4 class="etiquette">
              {tr("Budgets")}
              <button class="petit" onClick={() => liaisonDe(sync).regler(tr("Budget"))}>
                {c().budgets.length > 0 ? tr("Changer") : tr("Fixer un budget")}
              </button>
            </h4>
            <ul class="equipe-liste">
              <Index each={c().budgets} fallback={<li class="muted small">{tr("Aucun : tes agents dépensent sans limite.")}</li>}>
                {(b) => <Budget b={b()} />}
              </Index>
            </ul>
          </section>
          <section>
            <h4 class="etiquette">{tr("Abonnements")}</h4>
            <Index
              each={c().limites}
              fallback={<p class="muted small equipe-note">{tr("Rien d'annoncé. Claude Code et Codex disent ce qu'il reste après un premier message.")}</p>}
            >
              {(h) => (
                <ul class="equipe-liste" aria-label={nomHarness(h().harness)}>
                  <li class="muted small">{tr("{harness}, annoncé {quand}", { harness: nomHarness(h().harness), quand: ilYA(h().le, heure()) })}</li>
                  <Index each={h().limites}>
                    {(l) => {
                      const part = () => l().utilise ?? (l().epuisee ? 100 : 0);
                      const phrase = () =>
                        [
                          l().epuisee ? tr("épuisée") : l().utilise === null ? tr("reste inconnu") : tr("{part} % utilisés", { part: Math.floor(l().utilise!) }),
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
          <Show when={c().lignes.length > 0} fallback={<p class="muted small equipe-note">{tr("Aucun tour compté {periode}. Chaque réponse d'un agent s'ajoutera ici.", { periode: dit() })}</p>}>
            <Repartition titre={tr("Par agent")} groupes={parAgent(c().lignes)} />
            <Repartition titre={tr("Par modèle")} groupes={parModele(c().lignes, nomHarness)} />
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
          <div class="code-onglets" role="tablist" aria-label={tr("Équipe")}>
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
          <Choix label={tr("Période des coûts")} valeur={periode()} options={CHOIX} onChange={(v) => setPeriode(v as Periode)} />
        </div>
        <Show when={couts.error}>
          <p class="code-avis erreur" role="alert">
            <span>{tr("Les coûts ne se lisent pas : {erreur}", { erreur: errorText(couts.error) })}</span>
            <button class="court" onClick={() => void refetch()}>{tr("Réessayer")}</button>
          </p>
        </Show>
        <div class="equipe-page" role="tabpanel" aria-labelledby={`${props.id}-${onglet()}`}>
          <Switch>
            <Match when={onglet() === "agents"}>
              <ul class="equipe-arbre" aria-label={tr("Agents et sous-agents")}>
                <For each={rangs(props.agents).map((r) => r.agent.id)} fallback={<li class="vide">{tr("Aucun agent dans ce projet.")}</li>}>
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
