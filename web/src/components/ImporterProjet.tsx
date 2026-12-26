// « Importer un projet » : un fichier exporté par un Binome, et ce qu'il faut
// en savoir avant d'y travailler (docs/partage.md § 1).

import { For, Show, createSignal } from "solid-js";

import { errorText } from "../dossiers";
import { type Importe, direBilan, echangeApi } from "../echange";
import { ChoixFichier } from "./ChoixFichier";
import Modal from "./Modal";
import "../echange.css";

export default function ImporterProjet(props: { onOuvrir: (id: string) => void; onImporte: () => void; onClose: () => void }) {
  const [occupe, setOccupe] = createSignal(false);
  const [echec, setEchec] = createSignal<string | null>(null);
  const [importe, setImporte] = createSignal<Importe | null>(null);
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
    </Modal>
  );
}
