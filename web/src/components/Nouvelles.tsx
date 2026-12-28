import { For, type JSX, Match, Show, Switch, createEffect, createResource, createSignal, createUniqueId, on, onCleanup, untrack } from "solid-js";

import { api } from "../api";
import { ABSENCES, lireAppareil } from "../appareil";
import { errorText } from "../dossiers";
import { coutDe, jetons, jetonsDe, parAgent, temps, total } from "../equipe";
import {
  type DuProjet,
  type Nouvelle,
  type Ou,
  type Periode,
  type Resume,
  centre,
  debutDe,
  enBref,
  lireVisite,
  marquerVues,
  nonVues,
  noterGeste,
  periodes,
  relireCentre,
  setCible,
} from "../nouvelles";
import { ilYA } from "../quand";
import { Choix } from "./Champs";
import Icone, { type NomIcone } from "./Icone";
import Modal from "./Modal";

import "../nouvelles.css";
import { tr } from "../langues/langue";

/** Les nouvelles d'une même sorte ; rien si la liste est vide. */
function Liste(props: { titre: string; icone: NomIcone; classe: string; lignes: Nouvelle[]; neuves?: (n: Nouvelle) => boolean; onAller: (ou: Ou) => void }) {
  const id = createUniqueId();
  const dedans = (n: Nouvelle): JSX.Element => (
    <>
      <span class="nouvelle-texte">{n.texte}</span>
      <Show when={props.neuves?.(n)}>
        <span class="chip">{tr("nouveau")}</span>
      </Show>
      <Show when={n.quand}>{(q) => <time datetime={q()}>{ilYA(q(), Date.now())}</time>}</Show>
    </>
  );
  return (
    <Show when={props.lignes.length > 0}>
      <section class={`nouvelles-sorte ${props.classe}`} aria-labelledby={id}>
        <h4 id={id}>
          <Icone nom={props.icone} taille={15} />
          {props.titre}
        </h4>
        <ul>
          <For each={props.lignes}>
            {(n) => (
              <li>
                <Show when={n.ou} fallback={<div class="nouvelle">{dedans(n)}</div>}>
                  {(ou) => (
                    <button class="nouvelle" onClick={() => props.onAller(ou())}>
                      {dedans(n)}
                      <Icone nom="chevron" taille={14} />
                    </button>
                  )}
                </Show>
              </li>
            )}
          </For>
        </ul>
      </section>
    </Show>
  );
}

const Attentes = (p: { lignes: Nouvelle[]; neuves?: (n: Nouvelle) => boolean; onAller: (ou: Ou) => void }) => (
  <Liste titre={tr("T'attend")} icone="cloche" classe="attend" {...p} />
);
const Echecs = (p: { lignes: Nouvelle[]; neuves?: (n: Nouvelle) => boolean; onAller: (ou: Ou) => void }) => (
  <Liste titre={tr("A échoué")} icone="alerte" classe="echoue" {...p} />
);

/** Les chiffres de la période. */
function Chiffres(props: { stats: Resume["stats"] }) {
  const s = () => props.stats;
  const somme = () => total(s().agents);
  const tuiles = (): [string, string][] => [
    [tr("Messages"), String(s().messages)],
    [tr("Réponses"), String(s().reponses)],
    [tr("Travail des agents"), temps(somme().dureeMs)],
    [tr("Jetons"), jetons(jetonsDe(somme()))],
    [tr("Coût"), coutDe(somme())],
    [tr("Fichiers changés"), s().fichiers > 0 ? `${s().fichiers} (+${s().plus} −${s().moins})` : "0"],
    [tr("Flux lancés"), String(s().flux)],
  ];
  return (
    <section class="nouvelles-stats" aria-label={tr("Statistiques")}>
      <h4>
        <Icone nom="courbe" taille={15} />
        {tr("Statistiques")}
      </h4>
      <dl>
        <For each={tuiles()}>
          {([nom, valeur]) => (
            <div>
              <dt>{nom}</dt>
              <dd>{valeur}</dd>
            </div>
          )}
        </For>
      </dl>
      <Show when={s().agents.length > 0}>
        <div class="nouvelles-table">
          <table>
            <thead>
              <tr>
                <th scope="col">{tr("Agent")}</th>
                <th scope="col">{tr("Tours")}</th>
                <th scope="col">{tr("Temps")}</th>
                <th scope="col">{tr("Jetons")}</th>
                <th scope="col">{tr("Coût")}</th>
              </tr>
            </thead>
            <tbody>
              <For each={parAgent(s().agents)}>
                {(g) => (
                  <tr>
                    <th scope="row">{g.nom}</th>
                    <td>{g.somme.tours}</td>
                    <td>{temps(g.somme.dureeMs)}</td>
                    <td>{jetons(jetonsDe(g.somme))}</td>
                    <td>{coutDe(g.somme)}</td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
      </Show>
    </section>
  );
}

/** Ce qui s'est passé dans le projet pendant une période. */
function ResumeProjet(props: { projet: string; onAller: (ou: Ou) => void }) {
  const visite = lireVisite(props.projet);
  const choix = periodes(visite);
  const [periode, setPeriode] = createSignal<Periode>(choix[0].valeur);
  const [resume, { refetch }] = createResource(periode, (p) => api.resume(props.projet, debutDe(p, visite, Date.now())));
  return (
    <>
      <div class="nouvelles-periode">
        <Choix label={tr("Période")} valeur={periode()} options={choix} onChange={(v) => setPeriode(v as Periode)} />
      </div>
      <Switch>
        <Match when={resume.error}>
          <div class="erreur" role="alert">
            <strong>{tr("Résumé indisponible")}</strong>
            <p>{errorText(resume.error)}</p>
            <button onClick={() => void refetch()}>{tr("Réessayer")}</button>
          </div>
        </Match>
        <Match when={resume.latest}>
          {(r) => (
            <div aria-busy={resume.loading}>
              <Attentes lignes={r().attentes} onAller={props.onAller} />
              <Echecs lignes={r().echecs} onAller={props.onAller} />
              <Liste titre={tr("A changé")} icone="historique" classe="change" lignes={r().changements} onAller={props.onAller} />
              <Show when={!enBref(r())}>
                <p class="vide">{tr("Rien de neuf sur cette période.")}</p>
              </Show>
              <Chiffres stats={r().stats} />
            </div>
          )}
        </Match>
        <Match when={resume.loading}>
          <p class="muted">{tr("Chargement…")}</p>
        </Match>
      </Switch>
    </>
  );
}

type Vue = "avis" | "resume";
const ONGLETS: { id: Vue; nom: string }[] = [
  { id: "avis", nom: tr("Notifications") },
  { id: "resume", nom: tr("Résumé du projet") },
];

/** La fenêtre : ce qui attend et ce qui a échoué dans chaque projet ouvert ;
 * dans un projet, son résumé aussi. */
export function FenetreNouvelles(props: {
  /** Le projet ouvert. */
  projet?: string;
  vue?: Vue;
  onAller: (projet: string, ou: Ou) => void;
  onClose: () => void;
}) {
  const id = createUniqueId();
  const [vue, setVue] = createSignal<Vue>((props.projet && props.vue) || "avis");
  void relireCentre(api.notifications, () => props.projet ?? null);
  // Ce qui était neuf en ouvrant le reste tant que la fenêtre est là.
  const [neuves, setNeuves] = createSignal<string[]>([]);
  createEffect(() => {
    if (vue() !== "avis") return;
    const { projets } = centre();
    const arrivees = untrack(() => nonVues(projets));
    setNeuves((l) => [...l, ...arrivees]);
    untrack(() => marquerVues(projets));
  });
  const projets = () => {
    const pleins = centre().projets.filter((p) => p.attentes.length + p.echecs.length > 0);
    return [...pleins.filter((p) => p.id === props.projet), ...pleins.filter((p) => p.id !== props.projet)];
  };
  const Projet = (p: { p: DuProjet }) => {
    const neuve = (n: Nouvelle) => neuves().includes(`${p.p.id}/${n.cle}`);
    const aller = (ou: Ou) => props.onAller(p.p.id, ou);
    return (
      <section class="nouvelles-projet" aria-label={p.p.nom}>
        <h3>{p.p.nom}</h3>
        <Attentes lignes={p.p.attentes} neuves={neuve} onAller={aller} />
        <Echecs lignes={p.p.echecs} neuves={neuve} onAller={aller} />
      </section>
    );
  };
  return (
    <Modal title={tr("Notifications")} onClose={props.onClose}>
      <div class="nouvelles">
        <Show when={props.projet}>
          <div class="nouvelles-onglets" role="tablist" aria-label={tr("Notifications et résumé")}>
            <For each={ONGLETS}>
              {(o, i) => (
                <button
                  role="tab"
                  id={`${id}-${o.id}`}
                  aria-selected={vue() === o.id}
                  aria-controls={`${id}-panneau`}
                  tabindex={vue() === o.id ? 0 : -1}
                  onClick={() => setVue(o.id)}
                  onKeyDown={(e) => {
                    if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
                    const autre = ONGLETS[1 - i()].id;
                    setVue(autre);
                    document.getElementById(`${id}-${autre}`)?.focus();
                  }}
                >
                  {o.nom}
                </button>
              )}
            </For>
          </div>
        </Show>
        <div id={`${id}-panneau`} role={props.projet ? "tabpanel" : undefined} aria-labelledby={props.projet ? `${id}-${vue()}` : undefined}>
          <Show when={vue() === "avis"} fallback={<ResumeProjet projet={props.projet!} onAller={(ou) => props.onAller(props.projet!, ou)} />}>
            <Show when={centre().erreur}>
              <div class="erreur" role="alert">
                <strong>{tr("Le moteur ne répond pas")}</strong>
                <p>{tr("Cette liste est peut-être ancienne.")}</p>
                <button onClick={() => void relireCentre(api.notifications, () => props.projet ?? null)}>{tr("Réessayer")}</button>
              </div>
            </Show>
            <Show when={centre().lu || centre().erreur} fallback={<p class="muted">{tr("Chargement…")}</p>}>
              <For each={projets()} fallback={<p class="vide">{tr("Rien ne t'attend et rien n'a échoué depuis 24 heures.")}</p>}>
                {(p) => <Projet p={p} />}
              </For>
            </Show>
          </Show>
        </div>
      </div>
    </Modal>
  );
}

/** La cloche, avec le nombre de choses pas encore vues sur cet appareil. */
export function Cloche(props: { onOuvrir: () => void }) {
  const n = () => nonVues(centre().projets).length;
  const nom = () => (n() > 0 ? tr("Notifications, {n} à voir", { n: n() }) : tr("Notifications"));
  return (
    <button class="icon cloche" title={tr("Notifications")} aria-label={nom()} onClick={props.onOuvrir}>
      <Icone nom="cloche" />
      <Show when={n() > 0}>
        <span class="badge" aria-hidden="true">{n() > 99 ? "99+" : n()}</span>
      </Show>
    </button>
  );
}

/** Aller voir une nouvelle, dans ce projet ou un autre. */
export const allerVoir = (projet: string, ou: Ou) => setCible({ projet, ou });

/** Au premier geste après une absence, ce qui s'est passé, en une phrase : on
 * l'ouvre ou on l'écarte. */
export function Retour(props: { projet: string; onVoir: () => void }) {
  const [resume, setResume] = createSignal<Resume | null>(null);
  let dernier = 0;
  const geste = () => {
    const la = Date.now();
    // Un geste par 5 secondes suffit : bouger la souris en fait cent.
    if (la - dernier < 5000) return;
    dernier = la;
    const minutes = ABSENCES.find((a) => a.valeur === lireAppareil().absence)!.minutes;
    const parti = noterGeste(props.projet, la, minutes);
    if (parti === null) return;
    api.resume(props.projet, new Date(parti).toISOString()).then(
      (r) => setResume(enBref(r) ? r : null),
      // La fenêtre dira l'erreur à qui l'ouvre.
      () => setResume(null),
    );
  };
  createEffect(on(() => props.projet, () => geste()));
  const GESTES = ["pointermove", "pointerdown", "keydown", "wheel", "focus"] as const;
  for (const g of GESTES) window.addEventListener(g, geste, { capture: true, passive: true });
  onCleanup(() => GESTES.forEach((g) => window.removeEventListener(g, geste, { capture: true })));
  return (
    <Show when={resume()}>
      {(r) => (
        <div class="avis avis-montrer retour" role="status">
          <span>
            <strong>{tr("Pendant ton absence :")}</strong> {enBref(r())}.
          </span>
          <button class="small" onClick={() => (setResume(null), props.onVoir())}>{tr("Voir le résumé")}</button>
          <button class="icon" aria-label={tr("Écarter le résumé")} onClick={() => setResume(null)}>
            <Icone nom="fermer" taille={14} />
          </button>
        </div>
      )}
    </Show>
  );
}
