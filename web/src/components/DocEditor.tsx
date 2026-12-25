import { For, Show, createSignal, onCleanup } from "solid-js";

import { actorColor } from "../api";
import { compter } from "../mots";
import { retours } from "../retours";
import * as S from "../schema";
import { ProjectSync } from "../sync";
import Icone from "./Icone";
import Modal from "./Modal";
import "../canevas.css";

/** Éditeur de document Markdown, partagé en direct. M0 : texte brut ;
 * l'éditeur riche (ProseMirror ou CodeMirror lié à Loro) viendra ensuite. */
export default function DocEditor(props: { sync: ProjectSync; docId: string; onClose: () => void }) {
  const { sync } = props;
  const doc = () => sync.state.documents[props.docId];
  const titre = () => doc()?.title || "Sans titre";
  const mots = () => (doc()?.body.match(/\S+/g) ?? []).length;
  const [aSupprimer, setASupprimer] = createSignal(false);
  sync.presence({ document: props.docId });
  onCleanup(() => sync.presence({ document: null }));

  const readers = () => Object.values(sync.peers()).filter((p) => p.state?.document === props.docId);

  const remove = () => {
    setASupprimer(false);
    retours.apres(() => {
      sync.edit((d) => S.deleteDocument(d, props.docId), "suppression d'un document");
      props.onClose();
    });
  };

  return (
    <section class="doc-panel" aria-label="Document">
      <header>
        <input
          class="doc-title"
          aria-label="Titre du document"
          value={doc()?.title ?? ""}
          placeholder="Sans titre"
          onInput={(e) => sync.edit((d) => S.setDocumentTitle(d, props.docId, e.currentTarget.value), undefined, `titre ${props.docId}`)}
        />
        <div class="readers">
          <For each={readers()}>
            {(p) => (
              <span class="reader" title={p.actor.name}>
                <span class="dot" aria-hidden="true" style={{ background: actorColor(p.actor.id) }} />
                {p.actor.name.slice(0, 1).toUpperCase()}
              </span>
            )}
          </For>
        </div>
        <button class="icon" title="Supprimer" aria-label="Supprimer le document" onClick={() => setASupprimer(true)}>
          <Icone nom="supprimer" />
        </button>
        <button class="icon" title="Fermer" aria-label="Fermer le document" onClick={props.onClose}>
          <Icone nom="fermer" />
        </button>
      </header>
      <textarea
        class="doc-body"
        aria-label="Texte du document"
        value={doc()?.body ?? ""}
        placeholder="Écris ici, en Markdown…"
        onInput={(e) =>
          sync.edit((d) => S.childText(d, "documents", props.docId, "body").update(e.currentTarget.value), undefined, props.docId)
        }
      />
      <Show when={aSupprimer()}>
        <Modal
          title="Supprimer le document ?"
          onClose={() => setASupprimer(false)}
          pied={
            <>
              <button autofocus onClick={() => setASupprimer(false)}>
                Annuler
              </button>
              <button class="danger" onClick={remove}>
                Supprimer
              </button>
            </>
          }
        >
          <p class="doc-suppression">
            « {titre()} » · {compter(mots(), "mot")}
          </p>
        </Modal>
      </Show>
    </section>
  );
}
