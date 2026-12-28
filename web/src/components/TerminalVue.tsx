// La carte Terminal (docs/terminal.md) : un shell pour l'humain, dans le
// conteneur du projet, celui d'un agent, ou sur le PC s'il l'a permis. Le moteur
// garde le terminal : recharger la page le retrouve.

import { For, type JSX, Match, Show, Switch, createResource, createSignal } from "solid-js";

import { api } from "../api";
import { errorText } from "../dossiers";
import { doigt } from "../ecran";
import type { ProjectSync } from "../sync";
import { type EtatTerminal, type Lieu, urlTerminal } from "../terminal";
import ActionsCarte, { type PropsActions } from "./ActionsCarte";
import TerminalEcran from "./TerminalEcran";

/** Le temps que la carte se montre, et dise sa vraie taille. */
const DEPART = { cols: 80, rows: 24 };

export default function TerminalVue(
  props: PropsActions & { sync: ProjectSync; id: string; entete: (actions: JSX.Element) => JSX.Element },
) {
  const { sync } = props;
  const [terminal, setTerminal] = createSignal<EtatTerminal | null | undefined>(undefined);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  const [accord, setAccord] = createSignal(false);

  const ferme = () => terminal() !== undefined && (!terminal() || terminal()!.phase === "fini");
  const [lieux, { refetch }] = createResource(ferme, (oui) => (oui ? api.terminal.lieux(sync.projectId, props.id) : undefined));
  const faire = async (geste: () => Promise<unknown>) => {
    setOccupe(true);
    setErreur(null);
    try {
      await geste();
    } catch (e) {
      setErreur(errorText(e));
    }
    setOccupe(false);
  };
  // Prêt à écrire dès qu'il se montre ; au doigt, le clavier couvrirait tout.
  let prendre = false;
  const ouvrir = (lieu: Lieu) =>
    faire(async () => {
      prendre = !doigt();
      await api.terminal.ouvrir(sync.projectId, props.id, { lieu, accord: lieu.sorte === "pc", ...DEPART });
      setAccord(false);
    });
  const reprendre = () => {
    const oui = prendre;
    prendre = false;
    return oui;
  };

  const Choix = () => (
    <div class="terminal-choix">
      <Show when={!sync.readOnly()} fallback={<p>Le projet est en lecture seule : aucun terminal ne s'y ouvre.</p>}>
        <Switch>
          <Match when={lieux.error}>
            <p>{errorText(lieux.error)}</p>
            <button class="petit" onClick={() => void refetch()}>
              Réessayer
            </button>
          </Match>
          <Match when={accord()}>
            <p>
              <strong>Ouvrir un terminal sur ce PC ?</strong>
            </p>
            <p class="small">Ce que tu y tapes a tous tes droits : tes fichiers, tes comptes, tes programmes. Aucun conteneur ne le retient.</p>
            <div class="terminal-gestes">
              <button class="danger" disabled={occupe()} onClick={() => void ouvrir({ sorte: "pc" })}>
                Ouvrir sur ce PC
              </button>
              <button onClick={() => setAccord(false)}>Annuler</button>
            </div>
          </Match>
          <Match when={lieux.latest}>
            {(l) => (
              <>
                <p>{l().conteneur || l().agents.length > 0 || l().pc ? "Où ouvrir un terminal ?" : "Aucun endroit où ouvrir un terminal."}</p>
                <div class="terminal-gestes">
                  <Show when={l().conteneur}>
                    <button class="primary" disabled={occupe()} onClick={() => void ouvrir({ sorte: "projet" })}>
                      Conteneur du projet
                    </button>
                  </Show>
                  <For each={l().agents}>
                    {(a) => (
                      <button disabled={occupe()} onClick={() => void ouvrir({ sorte: "agent", id: a.id })}>
                        Conteneur de {a.nom}
                      </button>
                    )}
                  </For>
                  <Show when={l().pc}>
                    <button disabled={occupe()} onClick={() => setAccord(true)}>
                      Sur ce PC…
                    </button>
                  </Show>
                </div>
                <Show when={!l().conteneur}>
                  <p class="small">{l().raison ?? "Les conteneurs sont coupés dans les réglages de ce projet."}</p>
                </Show>
                <Show when={!l().pc}>
                  <p class="small">Pour un terminal hors conteneur : Réglages, « Code et terminal ».</p>
                </Show>
              </>
            )}
          </Match>
        </Switch>
      </Show>
    </div>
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
      <TerminalEcran
        class="carte-corps"
        url={urlTerminal(sync.projectId, props.id)}
        onEtat={setTerminal}
        occupe={occupe()}
        onFermer={() => void faire(() => api.terminal.fermer(sync.projectId, props.id))}
        erreur={erreur()}
        onErreur={setErreur}
        prendre={reprendre}
      >
        <Show when={ferme()}>
          <Choix />
        </Show>
      </TerminalEcran>
    </>
  );
}
