import { For, type JSX, Show, createResource, createSignal, onCleanup } from "solid-js";

import { api } from "../api";
import { type Execution, type Recette, type TableauRecettes, demandes, direEchec, enCours, enEchec, finJournal, portAnnonce } from "../apercu";

/** Le début se relit à ce rythme ; après ce temps sans réponse, on dit pourquoi. */
const RELECTURE_MS = 1000;
const PATIENCE_S = 8;
const LIGNES = 12;

type Commande = Pick<Recette, "commande" | "dossier" | "port">;

/** Ce que montre la carte Aperçu tant qu'aucune version ne répond : où on en
 * est, et toujours de quoi continuer (docs/apercu.md § 4). */
export default function ApercuAccueil(props: {
  projet: string;
  recette: string;
  tableau: TableauRecettes;
  execution: Execution | undefined;
  /** L'agent à qui demander ; `null` : le projet n'en a pas. */
  agent: string | null;
  onLancer: () => void;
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

  return (
    <div class="carte-figee" onPointerDown={(e) => e.stopPropagation()}>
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
              <p>Binome ne peut pas lire les recettes du projet.</p>
              <div class="apercu-gestes">
                <Demander texte={demandes.corriger(props.recette, props.tableau.erreur!)}>Demander à {props.agent} de corriger</Demander>
              </div>
            </>
          }
        >
          <Show
            when={!enCours(props.execution)}
            fallback={
              <Demarrage
                projet={props.projet}
                execution={props.execution!}
                definition={definition()}
                onPort={(port) => props.onDefinir({ ...definition()!, port })}
              />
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
                            <strong>Rien à montrer pour l'instant.</strong>
                          </p>
                          <p>
                            Binome ne reconnaît pas encore d'application web dans le projet. Dès qu'il en voit une, elle
                            s'affiche ici.
                          </p>
                          <div class="apercu-gestes">
                            <Demander texte={demandes.preparer(props.recette)}>Demander à {props.agent}</Demander>
                            <Saisir>Donner une commande</Saisir>
                          </div>
                        </>
                      }
                    >
                      <p>Quelle application montrer ?</p>
                      <ul class="apercu-recettes" role="list">
                        <For each={applications()}>
                          {(a) => (
                            <li>
                              <strong>{a.dossier}</strong>
                              <span class="mono small apercu-commande" title={a.commande}>{a.commande}</span>
                              <button class="small" aria-label={`Montrer ${a.dossier}`} onClick={() => props.onProposer(a.dossier)}>
                                Montrer
                              </button>
                            </li>
                          )}
                        </For>
                      </ul>
                      <Saisir>Une autre commande</Saisir>
                    </Show>
                  }
                >
                  <p>Binome a reconnu une application. Pour la montrer, il lancera :</p>
                  <p class="mono small">{proposee()!.commande}</p>
                  <div class="apercu-gestes">
                    <button class="primary" onClick={() => props.onProposer()}>Montrer l'application</button>
                    <Saisir>Une autre commande</Saisir>
                  </div>
                </Show>
              }
            >
              <p>{enEchec(props.execution) ? direEchec(props.execution!) : "L'application ne tourne pas."}</p>
              <p class="mono small">{definition()!.commande}</p>
              <div class="apercu-gestes">
                <button class="primary" onClick={props.onLancer}>Lancer l'application</button>
                <Show when={enEchec(props.execution)}>
                  <Demander texte={demandes.corriger(props.recette, props.execution!.resume ?? "")}>
                    Demander à {props.agent} de corriger
                  </Demander>
                </Show>
                <Saisir>Changer la commande</Saisir>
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
    return longue() && props.definition && port !== props.definition.port ? port : null;
  };
  return (
    <>
      <p role="status">L'application démarre… {secondes()} s</p>
      <pre class="apercu-debut mono small">{finJournal(journal.latest ?? "", LIGNES)}</pre>
      <Show
        when={autrePort()}
        fallback={
          <Show when={longue()}>
            <p class="small">
              Pas encore de réponse. Une première installation peut être longue ; sinon, l'application doit écouter le
              port <span class="mono">{props.definition?.port ?? "$PORT"}</span>.
            </p>
          </Show>
        }
      >
        {(port) => (
          <>
            <p class="small">L'application annonce le port {port()}, Binome en attend un autre.</p>
            <button onClick={() => props.onPort(port())}>Montrer le port {port()}</button>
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
  const [port, setPort] = createSignal(props.definition?.port ? String(props.definition.port) : "");
  return (
    <form
      class="apercu-commande-form"
      onSubmit={(e) => {
        e.preventDefault();
        props.onValider({ commande: commande(), dossier: dossier(), port: Number(port()) || undefined });
      }}
    >
      <label class="small">
        Commande qui lance l'application
        <input
          class="mono"
          required
          ref={(champ) => queueMicrotask(() => champ.focus())}
          placeholder="npm run dev -- --port $PORT"
          value={commande()}
          onInput={(e) => setCommande(e.currentTarget.value)}
        />
      </label>
      <label class="small">
        Dossier (vide : la racine du projet)
        <input class="mono" placeholder="web" value={dossier()} onInput={(e) => setDossier(e.currentTarget.value)} />
      </label>
      <label class="small">
        Port (vide : celui que Binome donne dans $PORT)
        <input type="number" min="1" max="65535" value={port()} onInput={(e) => setPort(e.currentTarget.value)} />
      </label>
      <div class="picker-actions">
        <button class="primary" disabled={!commande().trim()}>Enregistrer et lancer</button>
        <button type="button" class="ghost" onClick={props.onAnnuler}>Annuler</button>
      </div>
    </form>
  );
}
