import { For, onCleanup } from "solid-js";

import { actorColor } from "../api";
import * as S from "../schema";
import { ProjectSync } from "../sync";

/** Éditeur de document Markdown, partagé en direct. M0 : texte brut ;
 * l'éditeur riche (ProseMirror ou CodeMirror lié à Loro) viendra ensuite. */
export default function DocEditor(props: { sync: ProjectSync; docId: string; onClose: () => void }) {
  const { sync } = props;
  const doc = () => sync.state.documents[props.docId];
  sync.presence({ document: props.docId });
  onCleanup(() => sync.presence({ document: null }));

  const readers = () =>
    Object.values(sync.peers()).filter((p) => p.state?.document === props.docId);

  const remove = () => {
    if (!confirm("Supprimer ce document ?")) return;
    sync.edit((d) => S.deleteDocument(d, props.docId), "suppression d'un document");
    props.onClose();
  };

  return (
    <section class="doc-panel">
      <header>
        <input
          class="doc-title"
          value={doc()?.title ?? ""}
          placeholder="Titre"
          onInput={(e) => sync.edit((d) => S.setDocumentTitle(d, props.docId, e.currentTarget.value))}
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
        <button class="icon" title="Supprimer" onClick={remove}>
          Supprimer
        </button>
        <button class="icon" title="Fermer" onClick={props.onClose}>
          ×
        </button>
      </header>
      <textarea
        class="doc-body"
        value={doc()?.body ?? ""}
        placeholder="Écris ici, en Markdown…"
        onInput={(e) =>
          sync.edit((d) => S.childText(d, "documents", props.docId, "body").update(e.currentTarget.value))
        }
      />
    </section>
  );
}
