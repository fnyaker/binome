// Les signets (docs/reperes.md § 2) : la petite fenêtre qui nomme la vue à
// garder, et leur liste dans la barre latérale.

import { For, Show, createSignal } from "solid-js";

import { effacer, lister, renommer } from "../signets";
import type { ProjectSync } from "../sync";
import Icone from "./Icone";
import Modal from "./Modal";
import { tr } from "../langues/langue";

export function GarderVue(props: { onGarder: (nom: string) => void; onClose: () => void }) {
  const [nom, setNom] = createSignal("");
  const garder = (e: Event) => {
    e.preventDefault();
    if (!nom().trim()) return;
    props.onClose();
    props.onGarder(nom());
  };
  return (
    <Modal
      title={tr("Garder cette vue")}
      onClose={props.onClose}
      pied={
        <>
          <button onClick={props.onClose}>{tr("Annuler")}</button>
          <button class="primary" disabled={!nom().trim()} onClick={garder}>{tr("Garder")}</button>
        </>
      }
    >
      <form class="garder-vue" onSubmit={garder}>
        <label>
          {tr("Nom")}
          <input autofocus value={nom()} onInput={(e) => setNom(e.currentTarget.value)} />
        </label>
        <p class="muted small">{tr("Le signet montre cette place et ce zoom, à tous ceux du projet.")}</p>
      </form>
    </Modal>
  );
}

/** Rien tant qu'aucune vue n'est gardée. */
export default function Signets(props: { sync: ProjectSync; onAller: (id: string) => void }) {
  const { sync } = props;
  const l = () => lister(sync.state);
  const [enNom, setEnNom] = createSignal<string | null>(null);
  const nommer = (id: string, nom: string) => {
    if (enNom() !== id) return;
    setEnNom(null);
    if (nom.trim() && nom.trim() !== sync.state.signets?.[id]?.nom) sync.edit((d) => renommer(d, id, nom), tr("signet renommé"));
  };
  return (
    <Show when={l().length > 0}>
      <h3>{tr("Signets")}</h3>
      <ul class="tree signets" aria-label={tr("Signets")}>
        <For each={l().map(([id]) => id)}>
          {(id) => {
            const nom = () => sync.state.signets?.[id]?.nom || tr("Sans nom");
            return (
              <li>
                <Show
                  when={enNom() === id}
                  fallback={
                    <>
                      <button class="link" onClick={() => props.onAller(id)}>
                        <Icone nom="signet" taille={14} />
                        <span>{nom()}</span>
                      </button>
                      <button class="icon hover-only" title={tr("Renommer {nom}", { nom: nom() })} onClick={() => setEnNom(id)}>
                        <Icone nom="crayon" taille={14} />
                      </button>
                      <button
                        class="icon hover-only"
                        title={tr("Supprimer {nom}", { nom: nom() })}
                        onClick={() => sync.edit((d) => effacer(d, id), tr("signet supprimé"))}
                      >
                        <Icone nom="fermer" taille={14} />
                      </button>
                    </>
                  }
                >
                  <input
                    class="inline"
                    aria-label={tr("Nom du signet")}
                    value={nom()}
                    ref={(e) => queueMicrotask(() => (e.focus(), e.select()))}
                    onBlur={(e) => nommer(id, e.currentTarget.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") nommer(id, e.currentTarget.value);
                      if (e.key === "Escape") setEnNom(null);
                    }}
                  />
                </Show>
              </li>
            );
          }}
        </For>
      </ul>
    </Show>
  );
}
