import { For, Show } from "solid-js";

import * as S from "../schema";
import type { ProjectSync } from "../sync";
import Icone from "./Icone";
import { tr } from "../langues/langue";

/** Le chemin du canevas ouvert, depuis le canevas principal. */
export default function Chemin(props: { sync: ProjectSync; canvasId: string; onNavigate: (id: string) => void }) {
  const st = props.sync.state;
  const nom = (id: string) => st.canvases[id]?.name || tr("Sans nom");
  return (
    <nav class="crumbs" aria-label={tr("Chemin du canevas")}>
      <For each={S.canvasPath(st, props.canvasId)}>
        {(id, i) => (
          <>
            <Show when={i() > 0}>
              <Icone nom="chevron" taille={14} />
            </Show>
            <button
              class="link"
              classList={{ active: id === props.canvasId }}
              aria-current={id === props.canvasId ? "page" : undefined}
              title={nom(id)}
              onClick={() => props.onNavigate(id)}
            >
              {nom(id)}
            </button>
          </>
        )}
      </For>
    </nav>
  );
}
