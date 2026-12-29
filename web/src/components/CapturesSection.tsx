import { For } from "solid-js";

import { Settings } from "../api";
import { BORNES_IMAGES, ReglageImages } from "../captures";
import { AIDE_RACCOURCI, Nombre, Raccourci } from "./Champs";
import Ligne, { Groupe } from "./Ligne";
import { tr } from "../langues/langue";

const CHAMPS: { cle: ReglageImages; libelle: string }[] = [
  { cle: "imageMaxMb", libelle: tr("Taille d'une image (Mo)") },
  { cle: "imageMaxCount", libelle: tr("Images par message") },
  { cle: "clipSeconds", libelle: tr("Clip : durée (secondes)") },
  { cle: "clipFrames", libelle: tr("Clip : images gardées") },
];

/** Rubrique « Images et captures » des réglages de l'application (voir
 * docs/captures.md). */
export default function CapturesSection(props: { settings: Settings; save: (s: Settings) => Promise<void> }) {
  const s = () => props.settings;
  return (
    <section class="captures">
      <Groupe titre={tr("Images jointes et captures")}>
        <For each={CHAMPS}>
          {(c) => (
            <Ligne nom={c.libelle}>
              {(l) => (
                <Nombre
                  {...l}
                  min={BORNES_IMAGES[c.cle][0]}
                  max={BORNES_IMAGES[c.cle][1]}
                  valeur={s()[c.cle]}
                  onChange={(v) => props.save({ ...s(), [c.cle]: v })}
                />
              )}
            </Ligne>
          )}
        </For>
        <Ligne nom={tr("Capturer l'écran partagé")} aide={AIDE_RACCOURCI}>
          {(l) => (
            <Raccourci
              {...l}
              label={tr("Raccourci de capture")}
              valeur={s().captureShortcut}
              onChange={(captureShortcut) => props.save({ ...s(), captureShortcut })}
            />
          )}
        </Ligne>
      </Groupe>
    </section>
  );
}
