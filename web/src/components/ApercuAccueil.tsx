import { For, type JSX, Show, createResource, createSignal, onCleanup } from "solid-js";

import { api } from "../api";
import {
  type Commande,
  type Execution,
  type Recette,
  type TableauRecettes,
  demandes,
  direAttente,
  direEchec,
  enCours,
  enEchec,
  finJournal,
  portAnnonce,
  quoi,
  sansPage,
} from "../apercu";
import ApercuServices from "./ApercuServices";
import { tr } from "../langues/langue";

/** Le début se relit à ce rythme ; après ce temps sans réponse, on dit pourquoi. */
const RELECTURE_MS = 1000;
const PATIENCE_S = 8;
const LIGNES = 12;

/** Ce que montre la carte Aperçu tant qu'aucune version ne répond : où on en
 * est, et toujours de quoi continuer (docs/apercu.md § 4). */
export default function ApercuAccueil(props: {
  projet: string;
  recette: string;
  tableau: TableauRecettes;
  execution: Execution | undefined;
  /** L'agent à qui demander ; `null` : le projet n'en a pas. */
  agent: string | null;
  lectureSeule: boolean;
  onLancer: () => void;
  onEffacer: (() => void) | undefined;
  onDefinir: (c: Commande) => void;
  /** Accepte ce que Binome propose (d'un sous-dossier), puis le lance. */
  onProposer: (dossier?: string) => void;
  onDemander: (texte: string) => void;
}) {
  const [saisie, setSaisie] = createSignal(false);
  const definition = () => props.tableau.recettes[props.recette];
  const proposee = () => props.tableau.proposees?.[props.recette];
  // Binome n'écrit d'office que la recette habituelle.
  const applications = () => (props.recette === "montrer" ? props.tableau.applications : []);

  const Demander = (p: { texte: string; children: JSX.Element }) => (
    <Show when={props.agent}>
      <button onClick={() => props.onDemander(p.texte)}>{p.children}</button>
    </Show>
  );
  const Saisir = (p: { children: JSX.Element }) => <button class="ghost" onClick={() => setSaisie(true)}>{p.children}</button>;

  const Services = () => (
    <ApercuServices projet={props.projet} recette={props.recette} execution={props.execution} lectureSeule={props.lectureSeule} onEffacer={props.onEffacer} />
  );

  return (
    <div class="carte-figee">
      <Show when={!saisie()} fallback={
        <SaisieCommande
          definition={definition() ?? proposee()}
          onAnnuler={() => setSaisie(false)}
          onValider={(c) => {
            setSaisie(false);
            props.onDefinir(c);
          }}
        />
      }>
        <Show
          when={!props.tableau.erreur}
          fallback={
            <>
              <p>{tr("Binome ne peut pas lire les recettes du projet.")}</p>
              <div class="apercu-gestes">
                <Demander texte={demandes.corriger(props.recette, props.tableau.erreur!)}>{tr("Demander à {agent} de corriger", { agent: props.agent })}</Demander>
              </div>
            </>
          }
        >
          <Show
            when={!enCours(props.execution)}
            fallback={
              <Show
                when={sansPage(props.execution)}
                fallback={
                  <Demarrage
                    projet={props.projet}
                    execution={props.execution!}
                    definition={definition()}
                    onPort={(port) => props.onDefinir({ commande: definition()!.commande, dossier: definition()!.dossier, port })}
                  />
                }
              >
                <Show
                  when={props.execution!.bureau}
                  fallback={
                    <>
                      <p>{tr("Les services tournent. Aucun ne publie de page à montrer ici.")}</p>
                      <Services />
                    </>
                  }
                >
                  <p>
                    <strong>{tr("L'application est ouverte sur ton bureau.")}</strong>
                  </p>
                  <p>{tr("Elle a accès à ton écran, au son et au processeur graphique. Pour la garder dans cette carte : Réglages, « Applications à fenêtre ».")}</p>
                </Show>
              </Show>
            }
          >
            <Show
              when={definition()}
              fallback={
                <Show
                  when={proposee()}
                  fallback={
                    <Show
                      when={applications().length > 0}
                      fallback={
                        <>
                          <p>
                            <strong>{tr("Rien à montrer pour l'instant.")}</strong>
                          </p>
                          <p>{tr("Binome ne reconnaît pas encore d'application dans le projet. Dès qu'il en voit une, elle s'affiche ici.")}</p>
                          <div class="apercu-gestes">
                            <Demander texte={demandes.preparer(props.recette)}>{tr("Demander à {agent} de le préparer", { agent: props.agent })}</Demander>
                            <Saisir>{tr("Donner une commande")}</Saisir>
                          </div>
                        </>
                      }
                    >
                      <p>{tr("Quelle application montrer ?")}</p>
                      <ul class="apercu-recettes" role="list">
                        <For each={applications()}>
                          {(a) => (
                            <li>
                              <strong>{a.dossier}</strong>
                              <span class="mono small apercu-commande" title={a.commande}>{a.commande}</span>
                              <button class="small" aria-label={tr("Montrer {dossier}", { dossier: a.dossier })} onClick={() => props.onProposer(a.dossier)}>{tr("Montrer")}</button>
                            </li>
                          )}
                        </For>
                      </ul>
                      <Saisir>{tr("Une autre commande")}</Saisir>
                    </Show>
                  }
                >
                  <p>{tr("Binome a reconnu une application. Pour la montrer, il lancera :")}</p>
                  <p class="mono small">{quoi(proposee()!)}</p>
                  <div class="apercu-gestes">
                    <button class="primary" onClick={() => props.onProposer()}>{tr("Montrer l'application")}</button>
                    <Saisir>{tr("Une autre commande")}</Saisir>
                  </div>
                </Show>
              }
            >
              <p>
                {enEchec(props.execution)
                  ? direEchec(props.execution!)
                  : definition()?.compose
                    ? tr("Les services ne tournent pas.")
                    : tr("L'application ne tourne pas.")}
              </p>
              <Show when={definition()?.compose} fallback={<p class="mono small">{definition()?.commande}</p>}>
                <Services />
              </Show>
              <Show when={definition()?.ecran}>
                <p class="small">{tr("Sa fenêtre s'affiche dans cette carte, où tu la pilotes. Pour l'ouvrir sur ton bureau : Réglages, « Applications à fenêtre ».")}</p>
              </Show>
              <div class="apercu-gestes">
                <button class="primary" onClick={props.onLancer}>
                  {definition()?.compose ? tr("Lancer les services") : tr("Lancer l'application")}
                </button>
                <Show when={enEchec(props.execution)}>
                  <Demander
                    texte={
                      definition()?.compose
                        ? demandes.services(definition()!.compose!, props.execution!.resume ?? "")
                        : demandes.corriger(props.recette, props.execution!.resume ?? "")
                    }
                  >{tr("Demander à {agent} de corriger", { agent: props.agent })}</Demander>
                </Show>
                <Show when={!definition()?.compose}>
                  <Saisir>{tr("Changer la commande")}</Saisir>
                </Show>
              </div>
            </Show>
          </Show>
        </Show>
      </Show>
    </div>
  );
}

/** L'application démarre : depuis quand, ce qu'elle écrit, et le port qu'elle
 * annonce si ce n'est pas celui que Binome attend. */
function Demarrage(props: {
  projet: string;
  execution: Execution;
  definition: Recette | undefined;
  onPort: (port: number) => void;
}) {
  const debut = Date.now() - props.execution.duree * 1000;
  const [secondes, setSecondes] = createSignal(Math.round(props.execution.duree));
  const [journal, { refetch }] = createResource(() =>
    api.recettes.journal(props.projet, props.execution.recette).catch(() => ""),
  );
  const t = setInterval(() => {
    setSecondes(Math.round((Date.now() - debut) / 1000));
    void refetch();
  }, RELECTURE_MS);
  onCleanup(() => clearInterval(t));
  const longue = () => secondes() >= PATIENCE_S && props.execution.etat === "en-cours";
  const autrePort = () => {
    const port = portAnnonce(journal.latest ?? "");
    return longue() && !props.execution.ecran && !props.execution.services && props.definition && port !== props.definition.port ? port : null;
  };
  return (
    <>
      <p role="status">
        {props.execution.services
          ? tr("Les services démarrent… {secondes} s", { secondes: secondes() })
          : tr("L'application démarre… {secondes} s", { secondes: secondes() })}
      </p>
      <pre class="apercu-debut mono small">{finJournal(journal.latest ?? "", LIGNES)}</pre>
      <Show
        when={autrePort()}
        fallback={
          <Show when={longue()}>
            <p class="small">{direAttente(props.execution, props.definition?.port)}</p>
          </Show>
        }
      >
        {(port) => (
          <>
            <p class="small">{tr("L'application annonce le port {port}, Binome en attend un autre.", { port: port() })}</p>
            <button onClick={() => props.onPort(port())}>{tr("Montrer le port {port}", { port: port() })}</button>
          </>
        )}
      </Show>
    </>
  );
}

function SaisieCommande(props: {
  definition: Recette | undefined;
  onValider: (c: Commande) => void;
  onAnnuler: () => void;
}) {
  const [commande, setCommande] = createSignal(props.definition?.commande ?? "");
  const [dossier, setDossier] = createSignal(props.definition?.dossier ?? "");
  const [ecran, setEcran] = createSignal(!!props.definition?.ecran);
  const [port, setPort] = createSignal(props.definition?.port ? String(props.definition.port) : "");
  return (
    <form
      class="apercu-commande-form"
      onSubmit={(e) => {
        e.preventDefault();
        props.onValider({ commande: commande(), dossier: dossier(), port: (!ecran() && Number(port())) || undefined, ecran: ecran() });
      }}
    >
      <label class="small">
        {tr("Commande qui lance l'application")}
        <input
          class="mono"
          required
          ref={(champ) => queueMicrotask(() => champ.focus())}
          // pas-un-texte : exemple de commande
          placeholder="npm run dev -- --port $PORT"
          value={commande()}
          onInput={(e) => setCommande(e.currentTarget.value)}
        />
      </label>
      <label class="small">
        {tr("Dossier (vide : la racine du projet)")}
        <input
          class="mono"
          // pas-un-texte : exemple de dossier
          placeholder="web"
          value={dossier()}
          onInput={(e) => setDossier(e.currentTarget.value)}
        />
      </label>
      <label class="small apercu-case">
        <input type="checkbox" checked={ecran()} onChange={(e) => setEcran(e.currentTarget.checked)} />
        {tr("Elle ouvre une fenêtre (GTK, Qt, un jeu…), pas une page web")}
      </label>
      <Show when={!ecran()}>
        <label class="small">
          {tr("Port (vide : celui que Binome donne dans $PORT)")}
          <input type="number" min="1" max="65535" value={port()} onInput={(e) => setPort(e.currentTarget.value)} />
        </label>
      </Show>
      <div class="picker-actions">
        <button class="primary" disabled={!commande().trim()}>{tr("Enregistrer et lancer")}</button>
        <button type="button" class="ghost" onClick={props.onAnnuler}>{tr("Annuler")}</button>
      </div>
    </form>
  );
}
