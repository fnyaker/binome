// « Ajouter au projet… » : les options d'un modèle que le projet n'a pas encore
// (docs/modeles-de-projet.md § 3 et 5). L'ajout s'annule d'un seul geste.

import { Show, createResource, createSignal, createUniqueId } from "solid-js";

import { type ProjectAgent, type ProjectInfo, api } from "../api";
import { errorText } from "../dossiers";
import { agentsAbsents, agentsAjoutes, apports, avecAgents, basculer, dejaPosees, direAbsents, noms, phraseAjout } from "../projets";
import { projetsApi } from "../projetsApi";
import type { ProjectSync } from "../sync";
import { CasesOptions, ListeProjets } from "./CasesProjet";
import Modal from "./Modal";
import { tr } from "../langues/langue";

export default function AjouterAuProjet(props: {
  sync: ProjectSync;
  /** Les éléments posés, et une phrase qui le dit. */
  onAjoute: (elements: string[], phrase: string) => void;
  /** Les agents du projet ont changé. */
  onAgents: () => void;
  /** Annuler ou rétablir n'a pas pu changer les agents. */
  onErreur: (texte: string) => void;
  onClose: () => void;
}) {
  const { sync, onErreur, onAgents } = props;
  const id = sync.projectId;
  const form = createUniqueId();
  const [lecture, { refetch }] = createResource(async () => {
    const [modeles, recu] = await Promise.all([projetsApi.lister(), projetsApi.recu(id)]);
    return { modeles, recu };
  });
  const lu = () => (lecture.error ? undefined : lecture());
  const [voulu, setVoulu] = createSignal<string | null>(null);
  /** Au départ, le modèle du projet. */
  const modele = () => {
    const l = lu()?.modeles ?? [];
    return l.find((m) => m.id === (voulu() ?? lu()?.recu?.id)) ?? l[0];
  };
  const posees = () => dejaPosees(lu()?.recu, modele()?.id);
  const [choisies, setChoisies] = createSignal<string[]>([]);
  const [occupe, setOccupe] = createSignal(false);
  const [echec, setEchec] = createSignal<string | null>(null);

  const projet = async (): Promise<ProjectInfo> => (await api.listProjects()).find((p) => p.id === id)!;
  const ajouter = async () => {
    const m = modele()!;
    if (occupe() || choisies().length === 0) return;
    setOccupe(true);
    setEchec(null);
    try {
      const avant = (await projet()).agents;
      const ajout = await projetsApi.ajouter(
        id,
        m.id,
        choisies(),
        choisies().some((c) => posees().includes(c)),
      );
      let retires: ProjectAgent[] = [];
      /** Les agents ne sont pas dans le document : ils partent et reviennent à part. */
      const agents = async (annuler: boolean) => {
        const p = await projet();
        if (annuler) retires = agentsAjoutes(avant, p.agents, ajout.agents);
        const liste = annuler ? p.agents.filter((a) => !retires.includes(a)) : [...p.agents, ...retires];
        await api.projectSettings(id, avecAgents(p, liste));
        onAgents();
      };
      await sync.pose(
        ajout.elements,
        ajout,
        ajout.agents.length > 0
          ? (annuler) => void agents(annuler).catch((e) => onErreur(tr("Les agents de l'ajout n'ont pas suivi : {errorText}", { errorText: errorText(e) })))
          : undefined,
      );
      // Un réglage allumé se relit avec les agents.
      if (ajout.agents.length > 0 || ajout.reglages.length > 0) onAgents();
      const absents = agentsAbsents(apports(m.options, choisies()).agents, avant.map((a) => a.name), ajout.agents);
      props.onAjoute(ajout.elements, `${phraseAjout(noms(m.options, choisies()), ajout)} ${direAbsents(absents)}`.trimEnd());
    } catch (e) {
      setEchec(tr("Ajout impossible : {errorText}", { errorText: errorText(e) }));
      setOccupe(false);
    }
  };

  return (
    <Modal
      title={tr("Ajouter au projet")}
      wide
      onClose={props.onClose}
      pied={
        <>
          <Show when={echec()}>
            <p class="error projet-echec" role="alert">
              {echec()}
            </p>
          </Show>
          <button type="button" class="discret" onClick={props.onClose}>{tr("Annuler")}</button>
          <button type="submit" form={form} class="primary" disabled={occupe() || choisies().length === 0}>
            {occupe() ? tr("Ajout…") : tr("Ajouter")}
          </button>
        </>
      }
    >
      <form
        id={form}
        class="ajouter-au-projet"
        onSubmit={(e) => {
          e.preventDefault();
          void ajouter();
        }}
      >
        <Show
          when={!lecture.error}
          fallback={
            <div class="erreur" role="alert">
              <strong>{tr("Modèles illisibles")}</strong>
              <p>{errorText(lecture.error)}</p>
              <button type="button" onClick={() => void refetch()}>{tr("Réessayer")}</button>
            </div>
          }
        >
          <Show when={lu()} fallback={<p class="projet-attente">{tr("Chargement des modèles…")}</p>}>
            {(l) => (
              <Show when={modele()} fallback={<p class="projet-attente">{tr("Aucun modèle de projet.")}</p>}>
                {(m) => (
                  <div class="projet-colonnes">
                    <div class="projet-gauche">
                      <ListeProjets
                        modeles={l().modeles}
                        choisi={m().id}
                        onChoisir={(id) => {
                          setVoulu(id);
                          setChoisies([]);
                        }}
                      />
                    </div>
                    <section class="projet-droite" aria-label={tr("Options de {nom}", { nom: m().nom })}>
                      <header class="projet-tete">
                        <h3>{m().nom}</h3>
                      </header>
                      <CasesOptions
                        options={m().options}
                        choisies={choisies()}
                        posees={posees()}
                        onBasculer={(c) => setChoisies(basculer(m().options, choisies(), c, posees()))}
                      />
                    </section>
                  </div>
                )}
              </Show>
            )}
          </Show>
        </Show>
      </form>
    </Modal>
  );
}
