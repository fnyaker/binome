// « Nouveau projet » : le nom, un modèle ou rien, les cases, et le canevas qui
// en sortira (docs/modeles-de-projet.md § 5). Entrée crée.

import { Show, createResource, createSignal, createUniqueId } from "solid-js";

import { type ProjectInfo, api } from "../api";
import { errorText } from "../dossiers";
import { apports, basculer, precochees } from "../projets";
import { projetsApi } from "../projetsApi";
import ApercuProjet from "./ApercuProjet";
import { CasesOptions, ListeProjets } from "./CasesProjet";
import { Confirmer } from "./Champs";
import Modal from "./Modal";
import { tr } from "../langues/langue";

export default function NouveauProjet(props: {
  nom: string;
  onNom: (nom: string) => void;
  onCree: (p: ProjectInfo) => void;
  onClose: () => void;
}) {
  const form = createUniqueId();
  const [lecture, { refetch }] = createResource(projetsApi.lister);
  const modeles = () => (lecture.error ? [] : (lecture.latest ?? []));
  const [choisi, setChoisi] = createSignal("");
  const modele = () => modeles().find((m) => m.id === choisi());
  // Les cases de chaque modèle restent quand on va en voir un autre.
  const [cases, setCases] = createSignal<Record<string, string[]>>({});
  const choisies = () => cases()[choisi()] ?? precochees(modele()?.options ?? []);
  const [occupe, setOccupe] = createSignal(false);
  const [echec, setEchec] = createSignal<string | null>(null);

  const agir = async (quoi: string, f: () => Promise<void>) => {
    if (occupe()) return;
    setOccupe(true);
    setEchec(null);
    try {
      await f();
    } catch (e) {
      setEchec(`${quoi} : ${errorText(e)}`);
    }
    setOccupe(false);
  };
  const creer = () =>
    agir(tr("Création impossible"), async () => {
      const m = modele();
      props.onCree(await (m ? projetsApi.creer(props.nom, m.id, choisies()) : api.createProject(props.nom)));
    });
  const effacer = (id: string) =>
    agir(tr("Ce modèle ne s'efface pas"), async () => {
      await projetsApi.effacer(id);
      setChoisi("");
      await refetch();
    });

  return (
    <Modal
      title={tr("Nouveau projet")}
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
          <button type="submit" form={form} class="primary" disabled={occupe()}>
            {occupe() ? tr("Création…") : tr("Créer le projet")}
          </button>
        </>
      }
    >
      <form
        id={form}
        class="nouveau-projet"
        onSubmit={(e) => {
          e.preventDefault();
          void creer();
        }}
      >
        <label class="projet-nom-champ">
          {tr("Nom")}
          <input autofocus placeholder={tr("Nom du projet")} value={props.nom} onInput={(e) => props.onNom(e.currentTarget.value)} />
        </label>
        <div class="projet-colonnes">
          <div class="projet-gauche">
            <ListeProjets modeles={modeles()} choisi={choisi()} vierge onChoisir={setChoisi} />
            <Show when={lecture.loading && !lecture.latest}>
              <p class="projet-attente" role="status">{tr("Chargement des modèles…")}</p>
            </Show>
            <Show when={lecture.error}>
              <div class="erreur" role="alert">
                <strong>{tr("Modèles illisibles")}</strong>
                <p>{errorText(lecture.error)}</p>
                <button type="button" onClick={() => void refetch()}>{tr("Réessayer")}</button>
              </div>
            </Show>
          </div>
          <div class="projet-droite">
            <Show
              when={modele()}
              fallback={
                <div class="projet-vierge">
                  <h3>{tr("Projet vierge")}</h3>
                  <p>{tr("Un canevas vide, à remplir à ton rythme. Une option d'un modèle s'ajoute plus tard : « Ajouter au projet… », dans les options du canevas.")}</p>
                </div>
              }
            >
              {(m) => (
                <>
                  <section aria-label={tr("Options de {nom}", { nom: m().nom })}>
                    <header class="projet-tete">
                      <h3>{m().nom}</h3>
                      <Show when={!m().livre}>
                        <Confirmer
                          nom={tr("Effacer ce modèle")}
                          confirme={tr("Effacer pour de bon")}
                          disabled={occupe()}
                          onOui={() => void effacer(m().id)}
                        />
                      </Show>
                    </header>
                    <CasesOptions
                      options={m().options}
                      choisies={choisies()}
                      onBasculer={(c) => setCases({ ...cases(), [m().id]: basculer(m().options, choisies(), c) })}
                    />
                  </section>
                  <ApercuProjet modele={m().id} options={choisies()} apports={apports(m().options, choisies())} />
                </>
              )}
            </Show>
          </div>
        </div>
      </form>
    </Modal>
  );
}
