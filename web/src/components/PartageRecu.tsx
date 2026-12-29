// « Partager vers Binome » : ce qu'une autre application envoie, et le projet
// qui le reçoit (docs/telephone.md).

import { For, Show, createResource, createSignal, onCleanup } from "solid-js";

import { api } from "../api";
import { dernierProjet } from "../arrivee";
import { errorText } from "../dossiers";
import { type PartageRecu, jeterPartage, setAJoindre } from "../partageRecu";
import { Choix } from "./Champs";
import Icone from "./Icone";
import Modal from "./Modal";

import "../partageRecu.css";
import { tr } from "../langues/langue";

/** La valeur du choix « Nouveau projet ». */
const NEUF = "";

export default function FenetrePartage(props: {
  partage: PartageRecu;
  /** Le projet ouvert. */
  projet: string | null;
  onOuvrir: (projet: string) => void;
  onClose: () => void;
}) {
  const [projets] = createResource(async () => (await api.listProjects()).filter((p) => !p.archived));
  const [choisi, setChoisi] = createSignal<string | null>(null);
  const [nom, setNom] = createSignal("");
  const [occupe, setOccupe] = createSignal(false);
  const [echec, setEchec] = createSignal<string | null>(null);
  const images = props.partage.fichiers.filter((f) => f.type.startsWith("image/")).map((f) => ({ nom: f.name, url: URL.createObjectURL(f) }));
  onCleanup(() => images.forEach((i) => URL.revokeObjectURL(i.url)));
  const autres = props.partage.fichiers.filter((f) => !f.type.startsWith("image/"));
  /** Le choix de l'humain, sinon le projet ouvert, le dernier visité, ou le premier. */
  const cible = () => {
    const l = projets.latest ?? [];
    const voulus = [choisi(), props.projet, dernierProjet()];
    return choisi() ?? voulus.find((id) => l.some((p) => p.id === id)) ?? l[0]?.id ?? NEUF;
  };
  const jeter = () => {
    void jeterPartage();
    props.onClose();
  };
  const ajouter = async () => {
    setOccupe(true);
    setEchec(null);
    try {
      const projet = cible() || (await api.createProject(nom().trim())).id;
      setAJoindre({ projet, ...props.partage });
      props.onClose();
      props.onOuvrir(projet);
      void jeterPartage();
    } catch (e) {
      setEchec(errorText(e));
    }
    setOccupe(false);
  };
  return (
    <Modal
      title={tr("Partager vers Binome")}
      onClose={jeter}
      pied={
        <>
          <button onClick={jeter}>{tr("Ne pas garder")}</button>
          <button class="primary" disabled={occupe() || !projets.latest || (cible() === NEUF && !nom().trim())} onClick={() => void ajouter()}>{tr("Mettre dans le message")}</button>
        </>
      }
    >
      <div class="partage-recu">
        <Show when={props.partage.texte}>
          <blockquote>{props.partage.texte}</blockquote>
        </Show>
        <Show when={images.length > 0}>
          <ul class="partage-images" aria-label={tr("Images reçues")}>
            <For each={images}>{(i) => <li><img src={i.url} alt={i.nom} /></li>}</For>
          </ul>
        </Show>
        <Show when={autres.length > 0}>
          <ul class="partage-fichiers" aria-label={tr("Fichiers reçus")}>
            <For each={autres}>
              {(f) => (
                <li>
                  <Icone nom="document" />
                  {f.name || tr("Fichier sans nom")}
                </li>
              )}
            </For>
          </ul>
        </Show>
        <Show
          when={!projets.error}
          fallback={
            <p class="error" role="alert">{tr("Les projets ne se lisent pas : {errorText}", { errorText: errorText(projets.error) })}</p>
          }
        >
          <Show when={projets.latest} fallback={<p class="muted">{tr("Chargement…")}</p>}>
            {(l) => (
              <>
                <Show when={l().length > 0}>
                  <label class="partage-champ">
                    {tr("Projet")}
                    <Choix label={tr("Projet")} valeur={cible()} options={[...l().map((p) => ({ valeur: p.id, libelle: p.name })), { valeur: NEUF, libelle: tr("Nouveau projet…") }]} onChange={setChoisi} />
                  </label>
                </Show>
                <Show when={cible() === NEUF}>
                  <label class="partage-champ">
                    {tr("Nom du nouveau projet")}
                    <input value={nom()} onInput={(e) => setNom(e.currentTarget.value)} />
                  </label>
                </Show>
              </>
            )}
          </Show>
        </Show>
        <p class="muted small">{tr("Rien ne part tout seul : tu relis le message avant de l'envoyer.")}</p>
        <Show when={echec()}>
          <p class="error" role="alert">{echec()}</p>
        </Show>
      </div>
    </Modal>
  );
}
