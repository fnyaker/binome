import { For, Show, createSignal } from "solid-js";

import "./entretien.css";
import { sansInternet } from "../internet";
import Icone from "./Icone";
import Modal from "./Modal";

/** « Sans Internet » : discret, seulement quand il manque au PC ; le toucher dit
 * ce qui marche encore (docs/entretien.md § 4). */
export default function SansInternet(props: { court?: boolean }) {
  const [ouvert, setOuvert] = createSignal(false);
  return (
    <>
      <Show when={sansInternet()}>
        <button
          class="sans-internet"
          classList={{ court: props.court }}
          aria-label="Sans Internet : voir ce qui marche encore"
          title="Sans Internet"
          onClick={() => setOuvert(true)}
        >
          <Icone nom="horsLigne" taille={16} />
          <Show when={!props.court}>
            <span>Sans Internet</span>
          </Show>
        </button>
      </Show>
      <Show when={ouvert()}>
        <Modal title="Sans Internet" onClose={() => setOuvert(false)}>
          <Show when={sansInternet()} fallback={<p>Internet est revenu : tout marche.</p>}>
            {(c) => (
              <div class="sans-internet-detail">
                <p>Ce PC ne joint pas Internet. Binome continue, et le reste reprendra tout seul.</p>
                <h4>Marche encore</h4>
                <ul>
                  <For each={c().marche}>{(m) => <li>{m}</li>}</For>
                </ul>
                <h4>Attend Internet</h4>
                <ul>
                  <For each={c().attend}>{(a) => <li>{a}</li>}</For>
                </ul>
              </div>
            )}
          </Show>
        </Modal>
      </Show>
    </>
  );
}
