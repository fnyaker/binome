// « Garder comme modèle de projet » : le canevas de ce projet, à reprendre pour
// un autre (docs/modeles-de-projet.md § 3).

import { Show, createSignal } from "solid-js";

import type { ProjectInfo } from "../api";
import { errorText } from "../dossiers";
import { projetsApi } from "../projetsApi";
import Ligne, { Groupe } from "./Ligne";
import { tr } from "../langues/langue";

export default function GarderProjet(props: { projet: ProjectInfo }) {
  const [nom, setNom] = createSignal(props.projet.name);
  const [description, setDescription] = createSignal("");
  const [etat, setEtat] = createSignal(false);
  const [occupe, setOccupe] = createSignal(false);
  const [garde, setGarde] = createSignal<string | null>(null);
  const [echec, setEchec] = createSignal<string | null>(null);
  const garder = async (e: Event) => {
    e.preventDefault();
    if (occupe()) return;
    setOccupe(true);
    setEchec(null);
    setGarde(null);
    try {
      const d = { nom: nom().trim(), description: description().trim(), etat: etat() };
      await projetsApi.garder(props.projet.id, d);
      setGarde(d.nom);
    } catch (e) {
      setEchec(errorText(e));
    }
    setOccupe(false);
  };
  return (
    <form onSubmit={garder}>
      <Groupe
        titre={tr("Garder comme modèle de projet")}
        aide={tr("Les notes, les cartes et les sous-canevas ; chaque sous-canevas devient une option à cocher. Ni messages, ni fichiers, ni secrets, ni réglages.")}
      >
        <Ligne nom={tr("Nom du modèle")}>{(l) => <input {...l} type="text" required value={nom()} onInput={(e) => setNom(e.currentTarget.value)} />}</Ligne>
        <Ligne nom={tr("Description")}>
          {(l) => (
            <input {...l} type="text" placeholder={tr("Une phrase, montrée avec le modèle")} value={description()} onInput={(e) => setDescription(e.currentTarget.value)} />
          )}
        </Ligne>
        <Ligne nom={tr("Avec le contenu des cartes")} aide={tr("Les tâches d'un kanban, les lignes d'un tableau.")}>
          {(l) => <input {...l} type="checkbox" checked={etat()} onChange={(e) => setEtat(e.currentTarget.checked)} />}
        </Ligne>
        <div class="groupe-pied">
          <Show when={garde()}>
            {(n) => <p role="status">{tr("« {n} » est gardé. Il se choisit, et s'efface, dans « Nouveau projet ».", { n: n() })}</p>}
          </Show>
          <Show when={echec()}>
            <p class="error" role="alert">
              {echec()}
            </p>
          </Show>
          <button type="submit" class="primary" disabled={occupe() || nom().trim() === ""}>{tr("Garder ce projet")}</button>
        </div>
      </Groupe>
    </form>
  );
}
