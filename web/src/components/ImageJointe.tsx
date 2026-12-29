import { Show, createResource, createSignal, onCleanup } from "solid-js";

import { api } from "../api";
import { placeLibre } from "../captures";
import { ImageRef } from "../chat";
import { errorText } from "../dossiers";
import { ProjectSync } from "../sync";
import Modal from "./Modal";
import { tr } from "../langues/langue";

/** Une image d'un message : une vignette, qui s'agrandit et se pose dans le
 * canevas affiché. Lue avec le jeton, jamais par une adresse publique. */
export default function ImageJointe(props: { sync: ProjectSync; image: ImageRef; canevas: string }) {
  const projet = props.sync.projectId;
  const [blob] = createResource(() => api.images.lire(projet, props.image.id));
  const [grande, setGrande] = createSignal(false);
  const [note, setNote] = createSignal<string | null>(null);
  let url: string | undefined;
  const adresse = () => {
    const b = blob.error ? undefined : blob();
    return b && (url ??= URL.createObjectURL(b));
  };
  onCleanup(() => url && URL.revokeObjectURL(url));

  const poser = async () => {
    setNote(null);
    try {
      const place = placeLibre(Object.values(props.sync.state.elements), props.canevas);
      const r = await api.deposer(projet, blob()!, props.image.name, place);
      setNote(tr("Posée dans le canevas, copiée dans {chemin}.", { chemin: r.chemin }));
    } catch (e) {
      setNote(errorText(e));
    }
  };

  return (
    <Show when={!blob.error} fallback={<span class="context-chip">{tr("{name} : introuvable", { name: props.image.name })}</span>}>
      <button class="vignette" aria-label={tr("Agrandir {name}", { name: props.image.name })} title={props.image.name} onClick={() => setGrande(true)}>
        <img src={adresse()} alt={props.image.name} />
      </button>
      <Show when={grande()}>
        <Modal title={props.image.name} wide onClose={() => setGrande(false)}>
          <img class="image-grande" src={adresse()} alt={props.image.name} />
          <div class="picker-actions">
            <button disabled={!blob()} onClick={() => void poser()}>{tr("Poser dans le canevas")}</button>
          </div>
          <Show when={note()}>
            <p class="small" role="status">{note()}</p>
          </Show>
        </Modal>
      </Show>
    </Show>
  );
}
