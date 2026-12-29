import { For, Show, createSignal, onCleanup } from "solid-js";

import { actorColor } from "../api";
import { champGarde } from "../brouillons";
import { liaisonDe } from "../liaisonCode";
import { retours } from "../retours";
import * as S from "../schema";
import { ProjectSync } from "../sync";
import Icone from "./Icone";
import Markdown from "./Markdown";
import Modal from "./Modal";
import "../canevas.css";
import { tr, trn } from "../langues/langue";

/** Un document Markdown partagé en direct : on écrit le texte brut, on le lit
 * mis en forme. */
export default function DocEditor(props: { sync: ProjectSync; docId: string; onClose: () => void }) {
  const { sync } = props;
  const doc = () => sync.state.documents[props.docId];
  const titre = () => doc()?.title || tr("Sans titre");
  const mots = () => (doc()?.body.match(/\S+/g) ?? []).length;
  const [aSupprimer, setASupprimer] = createSignal(false);
  // Le même choix pour tous les documents, gardé par ce navigateur.
  const [mode, setMode] = champGarde("document.mode");
  const lire = () => mode() === "lire";
  sync.presence({ document: props.docId });
  onCleanup(() => sync.presence({ document: null }));

  const readers = () => Object.values(sync.peers()).filter((p) => p.state?.document === props.docId);

  const remove = () => {
    setASupprimer(false);
    retours.apres(() => {
      sync.edit((d) => S.deleteDocument(d, props.docId), tr("suppression d'un document"));
      props.onClose();
    });
  };

  return (
    <section class="doc-panel" aria-label={tr("Document")}>
      <header>
        <input
          class="doc-title"
          aria-label={tr("Titre du document")}
          value={doc()?.title ?? ""}
          placeholder={tr("Sans titre")}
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
        <button
          class="icon"
          title={lire() ? tr("Modifier") : tr("Lire mis en forme")}
          aria-label={lire() ? tr("Modifier le document") : tr("Lire le document mis en forme")}
          onClick={() => setMode(lire() ? "" : "lire")}
        >
          <Icone nom={lire() ? "crayon" : "oeil"} />
        </button>
        <button class="icon" title={tr("Supprimer")} aria-label={tr("Supprimer le document")} onClick={() => setASupprimer(true)}>
          <Icone nom="supprimer" />
        </button>
        <button class="icon" title={tr("Fermer")} aria-label={tr("Fermer le document")} onClick={props.onClose}>
          <Icone nom="fermer" />
        </button>
      </header>
      <Show
        when={lire()}
        fallback={
          <textarea
            class="doc-body"
            aria-label={tr("Texte du document")}
            value={doc()?.body ?? ""}
            placeholder={tr("Écris ici, en Markdown…")}
            onInput={(e) =>
              sync.edit((d) => S.childText(d, "documents", props.docId, "body").update(e.currentTarget.value), undefined, props.docId)
            }
          />
        }
      >
        <div class="doc-lecture" tabindex="0" role="region" aria-label={tr("Document mis en forme")}>
          <Show when={doc()?.body.trim()} fallback={<p class="vide">{tr("Document vide")}</p>}>
            <Markdown text={doc()!.body} onOuvrir={liaisonDe(sync).ouvrir} />
          </Show>
        </div>
      </Show>
      <Show when={aSupprimer()}>
        <Modal
          title={tr("Supprimer le document ?")}
          onClose={() => setASupprimer(false)}
          pied={
            <>
              <button autofocus onClick={() => setASupprimer(false)}>{tr("Annuler")}</button>
              <button class="danger" onClick={remove}>{tr("Supprimer")}</button>
            </>
          }
        >
          <p class="doc-suppression">
            {trn(mots(), "« {titre} » · {n} mot", "« {titre} » · {n} mots", { titre: titre() })}
          </p>
        </Modal>
      </Show>
    </section>
  );
}
