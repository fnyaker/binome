import { For, createResource } from "solid-js";

import { api } from "../api";
import { raccourcis } from "../raccourcis";
import Modal from "./Modal";

/** Tous les raccourcis, avec ceux que l'humain a réglés. */
export default function Raccourcis(props: { onClose: () => void }) {
  const [reglages] = createResource(() => api.settings().catch(() => null));
  return (
    <Modal title="Raccourcis clavier" onClose={props.onClose}>
      <For each={raccourcis(reglages() ?? null)}>
        {(g) => (
          <section class="raccourcis">
            <h3 class="etiquette">{g.titre}</h3>
            <dl>
              <For each={g.lignes}>
                {(l) => (
                  <div>
                    <dt>{l.geste}</dt>
                    <dd class="mono">{l.touches}</dd>
                  </div>
                )}
              </For>
            </dl>
          </section>
        )}
      </For>
    </Modal>
  );
}
