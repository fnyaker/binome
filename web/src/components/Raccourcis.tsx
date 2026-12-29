import { For } from "solid-js";

import { actionsOffertes } from "../actions";
import { raccourcis, regles } from "../raccourcis";
import { retours } from "../retours";
import Modal from "./Modal";
import { tr } from "../langues/langue";

/** Tous les raccourcis, avec ceux que l'humain a réglés. */
export default function Raccourcis(props: { onClose: () => void }) {
  // L'écran ouvert dit comment y aller ; la fenêtre se ferme d'abord.
  const reglerLesTouches = () => {
    props.onClose();
    retours.apres(() => actionsOffertes(null).find((a) => a.cle === "reglages:raccourcis")?.agir());
  };
  return (
    <Modal title={tr("Raccourcis clavier")} onClose={props.onClose} pied={<button onClick={reglerLesTouches}>{tr("Changer les raccourcis")}</button>}>
      <For each={raccourcis(regles())}>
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
