import { For, Show } from "solid-js";

import * as S from "../schema";
import type { ProjectSync } from "../sync";

/** Le chemin du canevas ouvert, depuis le canevas principal. */
export default function Chemin(props: { sync: ProjectSync; canvasId: string; onNavigate: (id: string) => void }) {
  const st = props.sync.state;
  return (
    <nav class="crumbs">
      <For each={S.canvasPath(st, props.canvasId)}>
        {(id, i) => (
          <>
            <Show when={i() > 0}>
              <span class="muted">›</span>
            </Show>
            <button class="link" classList={{ active: id === props.canvasId }} onClick={() => props.onNavigate(id)}>
              {st.canvases[id]?.name || "Sans nom"}
            </button>
          </>
        )}
      </For>
    </nav>
  );
}
