// « Importer un projet » : un fichier exporté par un Binome, et ce qu'il faut
// en savoir avant d'y travailler (docs/partage.md § 1).

import { For, Show, createSignal } from "solid-js";

import { errorText } from "../dossiers";
import { type Importe, direBilan, echangeApi } from "../echange";
import { enAttente } from "../plugins";
import { ChoixFichier } from "./ChoixFichier";
import FichePlugin from "./FichePlugin";
import Icone from "./Icone";
import Modal from "./Modal";
import "../echange.css";

export default function ImporterProjet(props: { onOuvrir: (id: string) => void; onImporte: () => void; onClose: () => void }) {
  const [occupe, setOccupe] = createSignal(false);
  const [echec, setEchec] = createSignal<string | null>(null);
  const [importe, setImporte] = createSignal<Importe | null>(null);
  const [fiche, setFiche] = createSignal(false);
  const [installes, setInstalles] = createSignal<string[]>([]);
  /** Ceux du fichier qui attendent encore un accord. */
  const attente = () => enAttente(importe()?.plugins ?? []).filter((f) => !installes().includes(f.empreinte));
  const absents = () => (importe()?.plugins ?? []).filter((d) => d.etat === "absent");
  const importer = async (f: File) => {
    setOccupe(true);
    setEchec(null);
    try {
      setImporte(await echangeApi.importer(f));
      props.onImporte();
    } catch (e) {
      setEchec(errorText(e));
    }
    setOccupe(false);
  };
  return (
    <Modal
      title="Importer un projet"
      onClose={props.onClose}
      pied={
        importe() && (
          <button class="primary" onClick={() => props.onOuvrir(importe()!.projet.id)}>
            Ouvrir « {importe()!.projet.name} »
          </button>
        )
      }
    >
      <Show
        when={importe()}
        fallback={
          <>
            <p class="muted">
              Un fichier <span class="mono">.binome</span>, exporté depuis les Réglages d'un projet. Il devient un nouveau projet : aucun des tiens ne change.
            </p>
            <ChoixFichier accepte=".binome,.zip" occupe={occupe()} enCours="Import en cours…" onFichier={importer} />
            <Show when={echec()}>
              <p class="error" role="alert">
                {echec()}
              </p>
            </Show>
          </>
        }
      >
        {(i) => (
          <div class="echange-bilan" role="status">
            <p>
              <strong>« {i().projet.name} » est importé.</strong> {direBilan(i())}
            </p>
            <Show when={attente().length > 0}>
              <h3 class="etiquette">Plugins reçus avec le projet</h3>
              <p>
                {attente().map((f) => `« ${f.nom} » ${f.version}`).join(", ")} : rien n'est installé sans ton accord. D'ici là, leurs cartes montrent « Plugin manquant ».
              </p>
              <button class="echange-plugins" onClick={() => setFiche(true)}>
                <Icone nom="plugin" taille={16} />
                Voir et installer…
              </button>
            </Show>
            <Show when={installes().length > 0}>
              <p>{installes().length === 1 ? "Un plugin est installé et allumé" : `${installes().length} plugins sont installés et allumés`} dans ce projet.</p>
            </Show>
            <Show when={absents().length > 0}>
              <h3 class="etiquette">Plugins à retrouver</h3>
              <p>Ils ne sont pas dans le fichier. Une fois le projet ouvert, donne leur fichier ou leur adresse dans ses Réglages, « Plugins ».</p>
              <ul>
                <For each={absents()}>
                  {(d) => (
                    <li>
                      « {d.nom} » {d.version} : {d.adresse ? <span class="mono small">{d.adresse}</span> : "sans adresse connue"}
                    </li>
                  )}
                </For>
              </ul>
            </Show>
            <Show when={i().attention.length > 0}>
              <h3 class="etiquette">Avant d'y travailler</h3>
              <ul>
                <For each={i().attention}>{(t) => <li>{t}</li>}</For>
              </ul>
            </Show>
            <Show when={i().ecarts.length > 0}>
              <details>
                <summary>Laissé de côté ({i().ecarts.length})</summary>
                <ul class="small">
                  <For each={i().ecarts}>{(t) => <li>{t}</li>}</For>
                </ul>
              </details>
            </Show>
          </div>
        )}
      </Show>
      <Show when={fiche()}>
        <FichePlugin
          plugins={attente().map((f) => ({ fiche: f }))}
          projet={{ id: importe()!.projet.id, nom: importe()!.projet.name }}
          recus
          onInstalle={(l) => setInstalles([...new Set([...installes(), ...l.map((f) => f.empreinte)])])}
          onClose={() => setFiche(false)}
        />
      </Show>
    </Modal>
  );
}
