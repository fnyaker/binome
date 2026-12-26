// Un son ou une vidéo (docs/fichier.md § 1). Le lecteur lit par morceaux ; un
// fichier réécrit reprend au même instant.

import { Show, createEffect, createSignal, on, onCleanup } from "solid-js";

import { nomDe } from "../../code";
import type { ContexteFichier } from "./contexte";
import { Rien, Telecharger } from "./Outils";

/** L'instant se garde au plus toutes les secondes. */
const PAS_S = 1;

export default function VueMedia(props: { f: ContexteFichier }) {
  const { f } = props;
  const video = f.infos().vue === "video";
  const [illisible, setIllisible] = createSignal(false);
  let lecteur!: HTMLMediaElement;
  let instant = f.gardee().instant ?? 0;
  const src = () => f.api.avecJeton(f.chemin, f.source(), f.infos().empreinte);
  createEffect(on(src, () => setIllisible(false), { defer: true }));
  const aller = (s: number) => {
    instant = s;
    if (lecteur?.readyState > 0) lecteur.currentTime = s;
  };
  createEffect(on(() => f.endroit()?.n, () => {
    const s = f.endroit()?.endroit.instant;
    if (s !== undefined) aller(s);
  }));
  const communs = {
    controls: true,
    preload: "metadata" as const,
    "aria-label": nomDe(f.chemin),
    onLoadedMetadata: () => instant > 0 && (lecteur.currentTime = Math.min(instant, lecteur.duration || instant)),
    onTimeUpdate: () => {
      if (Math.abs(lecteur.currentTime - instant) < PAS_S) return;
      instant = lecteur.currentTime;
      f.garder({ instant });
    },
    onError: () => setIllisible(true),
  };
  onCleanup(() => {
    // Sans cela, la vidéo continue de se télécharger hors de la page.
    lecteur?.pause();
    lecteur?.removeAttribute("src");
    lecteur?.load();
  });
  return (
    <Show
      when={!illisible()}
      fallback={
        <Rien icone="document" titre={video ? "Ce navigateur ne lit pas cette vidéo." : "Ce navigateur ne lit pas ce son."}>
          <p>Son format lui est inconnu, ou le fichier est abîmé.</p>
          <Telecharger f={f} />
        </Rien>
      }
    >
      <div class="fichier-scene fichier-media" classList={{ son: !video }}>
        <Show when={video} fallback={<audio ref={(e) => (lecteur = e)} src={src()} {...communs} />}>
          <video ref={(e) => (lecteur = e)} src={src()} playsinline {...communs} />
        </Show>
      </div>
    </Show>
  );
}
