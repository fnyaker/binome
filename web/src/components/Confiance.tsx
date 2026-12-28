import { For, Show } from "solid-js";

import { type Badge, fichierDe } from "../confiance";
import type { Plage } from "../liaisonCode";

/** Le badge d'une réponse : sa confiance, et au clic ce qui est incertain et
 * d'où elle vient. */
export default function Confiance(props: { badge: Badge; onOuvrir: (chemin: string, lignes?: Plage) => void }) {
  const b = () => props.badge;
  return (
    <details class="confiance small" data-niveau={b().niveau}>
      <summary>
        <span class="confiance-jauge" aria-hidden="true">
          <i />
          <i />
          <i />
        </span>
        Confiance {b().niveau}
        <Show when={b().incertain}>
          <span class="confiance-doute">{b().incertain}</span>
        </Show>
      </summary>
      <p>{b().incertain ? `Incertain : ${b().incertain}` : "L'agent ne signale aucune incertitude."}</p>
      <Show when={b().sources.length > 0} fallback={<p>Aucune source citée : à vérifier.</p>}>
        <ul aria-label="Sources">
          <For each={b().sources}>
            {(s) => {
              const f = fichierDe(s);
              return (
                <li>
                  {f ? (
                    <button type="button" class="discret mono" onClick={() => props.onOuvrir(f.chemin, f.lignes)}>
                      {s}
                    </button>
                  ) : (
                    s
                  )}
                </li>
              );
            }}
          </For>
        </ul>
      </Show>
    </details>
  );
}
