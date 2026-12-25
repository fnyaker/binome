// La bibliothèque des modèles de cartes et de canevas (docs/modeles.md § 5).

import { For, Show, createSignal } from "solid-js";

import { type ModeleInfo, api } from "../api";
import { errorText } from "../dossiers";
import { parNiveau } from "../modeles";
import Modal from "./Modal";

export default function Bibliotheque(props: {
  projet: string;
  modeles: ModeleInfo[];
  onPoser: (m: ModeleInfo) => Promise<void>;
  onChange: () => unknown;
  onClose: () => void;
}) {
  const [erreur, setErreur] = createSignal<string | null>(null);
  // Effacer un modèle ne se rattrape pas : le bouton demande une seconde fois.
  const [aEffacer, setAEffacer] = createSignal<ModeleInfo | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  const agir = async (f: () => Promise<unknown>) => {
    setErreur(null);
    setOccupe(true);
    try {
      await f();
    } catch (e) {
      setErreur(errorText(e));
    }
    setOccupe(false);
  };
  const effacer = (m: ModeleInfo) => {
    if (aEffacer() !== m) return setAEffacer(m);
    void agir(async () => {
      await api.modeles.effacer(props.projet, m);
      await props.onChange();
    });
  };
  return (
    <Modal title="Modèles" wide onClose={props.onClose}>
      <p class="muted small">
        Une carte posée est une copie : l'adapter ne change pas le modèle. Pour garder une carte comme modèle, ouvre ses
        réglages.
      </p>
      <Show when={erreur()}>
        <p class="error" role="alert">
          {erreur()}
        </p>
      </Show>
      <For each={parNiveau(props.modeles)}>
        {(g) => (
          <section class="bibliotheque">
            <h3>{g.titre}</h3>
            <ul role="list">
              <For each={g.modeles}>
                {(m) => (
                  <li>
                    <div>
                      <strong>{m.nom}</strong>
                      <span class="muted small">
                        {m.canevas ? " canevas" : " carte"}, version {m.version}
                      </span>
                      <p class="muted small">{m.description}</p>
                    </div>
                    <Show when={m.niveau !== "livre"}>
                      <button
                        class="small"
                        aria-label={`${aEffacer() === m ? "Effacer pour de bon" : "Effacer"} ${m.nom}`}
                        disabled={occupe()}
                        onClick={() => effacer(m)}
                        onBlur={() => setAEffacer(null)}
                      >
                        {aEffacer() === m ? "Effacer pour de bon" : "Effacer"}
                      </button>
                    </Show>
                    <button disabled={occupe()} aria-label={`Poser ${m.nom}`} onClick={() => agir(() => props.onPoser(m))}>
                      Poser
                    </button>
                  </li>
                )}
              </For>
            </ul>
          </section>
        )}
      </For>
    </Modal>
  );
}
