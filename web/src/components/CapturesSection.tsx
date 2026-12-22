import { For } from "solid-js";

import { Settings } from "../api";
import { BORNES_IMAGES, ReglageImages, bornerImages } from "../captures";
import { parseShortcut, shortcutFromEvent } from "../securite";

const CHAMPS: { cle: ReglageImages; libelle: string }[] = [
  { cle: "imageMaxMb", libelle: "Taille d'une image (Mo)" },
  { cle: "imageMaxCount", libelle: "Images par message" },
  { cle: "clipSeconds", libelle: "Clip : durée (secondes)" },
  { cle: "clipFrames", libelle: "Clip : images gardées" },
];

/** Rubrique « Images et captures » des réglages de l'application (voir
 * docs/captures.md). */
export default function CapturesSection(props: { settings: Settings; save: (s: Settings) => Promise<void> }) {
  const s = () => props.settings;
  return (
    <section class="captures">
      <h3>Images et captures</h3>
      <p class="muted small">
        Colle, dépose ou choisis une image dans la conversation, ou partage ton écran et captures-en un moment. Rien
        n'est capturé sans ton geste, et une image ne part qu'avec le message.
      </p>
      <For each={CHAMPS}>
        {(c) => (
          <label class="field">
            {c.libelle}
            <input
              type="number"
              step="1"
              min={BORNES_IMAGES[c.cle][0]}
              max={BORNES_IMAGES[c.cle][1]}
              aria-label={c.libelle}
              value={s()[c.cle]}
              onChange={(e) => {
                const v = bornerImages(c.cle, e.currentTarget.valueAsNumber);
                e.currentTarget.value = String(v ?? s()[c.cle]);
                if (v !== null) void props.save({ ...s(), [c.cle]: v });
              }}
            />
          </label>
        )}
      </For>
      <label class="field">
        Capturer l'écran partagé
        <input
          class="mono"
          aria-label="Raccourci de capture"
          readOnly
          value={s().captureShortcut}
          onKeyDown={(e) => {
            if (e.key === "Tab") return;
            e.preventDefault();
            const combo = shortcutFromEvent(e);
            if (combo && parseShortcut(combo)) void props.save({ ...s(), captureShortcut: combo });
          }}
        />
      </label>
    </section>
  );
}
