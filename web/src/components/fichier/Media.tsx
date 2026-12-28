// Un son ou une vidéo (docs/fichier.md § 1). Le lecteur lit par morceaux ; un
// fichier réécrit reprend au même instant.

import { Show, createEffect, createSignal, on, onCleanup, onMount } from "solid-js";

import { nomDe } from "../../code";
import { instantLu } from "../../fichier";
import type { Lieu } from "../../annotations";
import type { ContexteFichier } from "./contexte";
import { decouper } from "./decoupe";
import Icone from "../Icone";
import { BarreOutils, Rien, Telecharger } from "./Outils";
import { tr } from "../../langues/langue";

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
  const [ici, setIci] = createSignal(instant);
  /** L'image de la vidéo à cet instant. */
  const image = async (ou: Lieu) => {
    lecteur.pause();
    if (ou.instant !== undefined && Math.abs(lecteur.currentTime - ou.instant) > 0.05) {
      const arrive = new Promise((ok) => lecteur.addEventListener("seeked", ok, { once: true }));
      lecteur.currentTime = ou.instant;
      await arrive;
    }
    const v = lecteur as HTMLVideoElement;
    return v.videoWidth ? decouper(v, v.videoWidth, v.videoHeight) : null;
  };
  onMount(() => {
    const duree = () => (Number.isFinite(lecteur.duration) ? lecteur.duration : undefined);
    onCleanup(f.annoter.poserVue({ etendue: () => ({ duree: duree() }), ...(video && { image }) }));
  });
  const annoterIci = () => {
    lecteur.pause();
    void f.annoter.commencer({ instant: Math.round(lecteur.currentTime * 10) / 10 }, "");
  };
  const communs = {
    controls: true,
    preload: "metadata" as const,
    "aria-label": nomDe(f.chemin),
    onLoadedMetadata: () => instant > 0 && (lecteur.currentTime = Math.min(instant, lecteur.duration || instant)),
    onTimeUpdate: () => {
      setIci(lecteur.currentTime);
      if (Math.abs(lecteur.currentTime - instant) < PAS_S) return;
      instant = lecteur.currentTime;
      f.garder({ instant });
    },
    onSeeked: () => setIci(lecteur.currentTime),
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
        <Rien icone="document" titre={video ? tr("Ce navigateur ne lit pas cette vidéo.") : tr("Ce navigateur ne lit pas ce son.")}>
          <p>{tr("Son format lui est inconnu, ou le fichier est abîmé.")}</p>
          <Telecharger f={f} />
        </Rien>
      }
    >
      <Show when={f.annotable()}>
        <BarreOutils f={f}>
          <button class="court" onClick={annoterIci}>
            <Icone nom="crayon" taille={14} />
            {tr("Annoter à {instantLu}", { instantLu: instantLu(ici()) })}
          </button>
        </BarreOutils>
      </Show>
      <div class="fichier-scene fichier-media" classList={{ son: !video }}>
        <Show when={video} fallback={<audio ref={(e) => (lecteur = e)} src={src()} {...communs} />}>
          <video ref={(e) => (lecteur = e)} src={src()} playsinline {...communs} />
        </Show>
      </div>
    </Show>
  );
}
