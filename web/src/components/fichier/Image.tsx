// Une image, un SVG ou un dessin (docs/fichier.md § 1) : ajustée, à sa taille,
// de près ; elle se déplace au doigt, à la souris ou à la molette. Un SVG reste
// dans une balise <img> : le navigateur n'y lance rien et n'y charge rien.

import { type JSX, Show, createEffect, createSignal, on, onCleanup, onMount } from "solid-js";

import type { Lieu } from "../../annotations";
import { nomDe } from "../../code";
import { type Taille, type Zoom, cran, echelleDe, recentrer } from "../../loupe";
import { Echec } from "../CodeDifference";
import { type ContexteFichier, creerPlace } from "./contexte";
import { decouper } from "./decoupe";
import { BarreOutils, CommandesZoom, Rien, toucheZoom } from "./Outils";
import { BoutonAnnoter, InviteTrace, Zones, creerTrace } from "./Zones";
import { tr } from "../../langues/langue";

/** Les octets du fichier en adresse d'image, relus quand il change ; l'ancienne
 * reste en attendant. */
export function creerAdresse(f: ContexteFichier) {
  const [adresse, setAdresse] = createSignal<string | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  let courante: string | undefined;
  let tour = 0;
  const lire = async () => {
    const n = ++tour;
    setErreur(null);
    try {
      const b = await f.api.octets(f.chemin, f.source());
      if (n !== tour) return;
      const ancienne = courante;
      setAdresse((courante = URL.createObjectURL(b)));
      if (ancienne) setTimeout(() => URL.revokeObjectURL(ancienne), 1000);
    } catch (e) {
      if (n === tour) setErreur((e as Error).message);
    }
  };
  createEffect(on(() => `${f.source()?.version} ${f.source()?.cote} ${f.infos().empreinte}`, () => void lire()));
  onCleanup(() => {
    tour = -1;
    if (courante) URL.revokeObjectURL(courante);
  });
  return { adresse, erreur, lire };
}

export default function VueImage(props: { f: ContexteFichier }) {
  const a = creerAdresse(props.f);
  return (
    <Show when={a.adresse()} fallback={<Attente erreur={a.erreur()} onReessayer={() => void a.lire()} />}>
      {(src) => <Loupe f={props.f} src={src()} alt={nomDe(props.f.chemin)} annotable />}
    </Show>
  );
}

export function Attente(props: { erreur: string | null; onReessayer: () => void }) {
  return (
    <Show when={props.erreur} fallback={<p class="code-attente">{tr("Chargement…")}</p>}>
      {(e) => <Echec texte={e()} onReessayer={props.onReessayer} />}
    </Show>
  );
}

/** La marge laissée autour d'une image ajustée. */
const MARGE = 32;

/** Une image à regarder de près. Son zoom et sa place se gardent. */
export function Loupe(props: {
  f: ContexteFichier;
  src: string;
  alt: string;
  uni?: boolean;
  annotable?: boolean;
  /** La vraie taille, quand `src` n'en est qu'un aperçu. */
  taille?: Taille | null;
  /** Ce qui se pose sur l'image, à sa mesure. */
  dessus?: JSX.Element;
}) {
  const { f } = props;
  const depart = f.gardee();
  const [zoom, setZoom] = createSignal<Zoom | undefined>(depart.zoom);
  const [lue, setLue] = createSignal<Taille | null>(null);
  const image = () => lue() && (props.taille ?? lue());
  const [cadre, setCadre] = createSignal<Taille>({ w: 0, h: 0 });
  const [illisible, setIllisible] = createSignal(false);
  const echelle = () => echelleDe(zoom(), image() ?? { w: 0, h: 0 }, { w: cadre().w - MARGE, h: cadre().h - MARGE });
  let scene!: HTMLDivElement;
  createEffect(on(() => props.src, () => setIllisible(false), { defer: true }));
  onMount(() => {
    const mesure = new ResizeObserver(([e]) => setCadre({ w: e.contentRect.width, h: e.contentRect.height }));
    mesure.observe(scene);
    onCleanup(() => mesure.disconnect());
  });

  /** Change l'échelle en gardant au même endroit ce qui est au point visé. */
  const regler = (z: Zoom, vise = { x: scene.clientWidth / 2, y: scene.clientHeight / 2 }) => {
    const avant = echelle();
    const [x, y] = [scene.scrollLeft, scene.scrollTop];
    setZoom(z);
    const rapport = echelle() / avant;
    scene.scrollTo(recentrer(x, vise.x, rapport), recentrer(y, vise.y, rapport));
    f.garder({ zoom: z });
  };
  const parCran = (sens: 1 | -1) => regler(cran(echelle(), sens));

  // La place se retrouve une fois l'image arrivée.
  let placee = false;
  const placer = () => {
    if (placee) return;
    placee = true;
    if (depart.x || depart.y) scene.scrollTo(depart.x ?? 0, depart.y ?? 0);
  };
  const retenir = creerPlace(f);
  const surDefilement = () => placee && retenir({ x: scene.scrollLeft, y: scene.scrollTop });

  // ---- Annoter ---------------------------------------------------------------------

  const trace = creerTrace(f, () => {
    const el = scene.querySelector<HTMLElement>(".fichier-papier");
    return el && { el };
  });
  onMount(() => {
    if (!props.annotable) return;
    const image = async (ou: Lieu) => {
      const i = scene.querySelector("img");
      return i && decouper(i, i.naturalWidth || 300, i.naturalHeight || 150, ou.zone);
    };
    onCleanup(f.annoter.poserVue({ etendue: () => ({}), image }));
  });

  // Tirer l'image à la souris ; au doigt, le navigateur la fait défiler.
  let tire: { x: number; y: number } | null = null;
  const surAppui = (e: PointerEvent) => {
    if (props.annotable && trace.appui(e)) return;
    if (e.button !== 0 || e.pointerType === "touch" || e.target !== scene.querySelector("img")) return;
    tire = { x: e.clientX, y: e.clientY };
    scene.setPointerCapture(e.pointerId);
    scene.focus({ preventScroll: true });
    e.preventDefault();
  };
  const surTrait = (e: PointerEvent) => {
    trace.trait(e);
    if (!tire) return;
    // Le canevas peut être zoomé : un pixel de l'écran n'est pas un pixel de la carte.
    const k = scene.getBoundingClientRect().width / scene.offsetWidth || 1;
    scene.scrollBy((tire.x - e.clientX) / k, (tire.y - e.clientY) / k);
    tire = { x: e.clientX, y: e.clientY };
  };
  const pointDe = (e: MouseEvent) => {
    const r = scene.getBoundingClientRect();
    const k = r.width / scene.offsetWidth || 1;
    return { x: (e.clientX - r.left) / k, y: (e.clientY - r.top) / k };
  };
  const agrandissable = () => !!image() && (image()!.w * echelle() > cadre().w || image()!.h * echelle() > cadre().h);

  return (
    <>
      <BarreOutils f={f}>
        <CommandesZoom echelle={echelle()} zoom={zoom()} onCran={parCran} onZoom={(z) => regler(z)} />
        <Show when={props.annotable && !illisible()}>
          <BoutonAnnoter f={f} />
        </Show>
        <Show when={image()}>
          {(t) => (
            <span class="fichier-detail mono" title={tr("Taille de l'image, en pixels")}>
              {Math.round(t().w)} × {Math.round(t().h)}
            </span>
          )}
        </Show>
      </BarreOutils>
      <Show when={props.annotable}>
        <InviteTrace f={f} tout={tr("Toute l'image")} lieu={() => ({})} />
      </Show>
      <div
        ref={scene}
        class="fichier-scene fichier-image"
        classList={{ tirable: agrandissable(), uni: props.uni, trace: props.annotable && f.annoter.trace() }}
        role="region"
        aria-label={tr("Image {alt}", { alt: props.alt })}
        tabindex="0"
        on:keydown={(e: KeyboardEvent) => toucheZoom(e, parCran, regler)}
        onScroll={surDefilement}
        onPointerDown={surAppui}
        onPointerMove={surTrait}
        onPointerUp={() => ((tire = null), trace.lache())}
        onPointerCancel={() => ((tire = null), trace.fin())}
        onDblClick={(e) => regler(echelle() < 1 ? 1 : zoom() === "page" || !zoom() ? 2 : "page", pointDe(e))}
      >
        <Show
          when={!illisible()}
          fallback={
            <Rien icone="image" titre={tr("Cette image ne se lit pas.")}>
              <p>{tr("Le fichier est peut-être abîmé, ou encore en train de s'écrire.")}</p>
            </Rien>
          }
        >
          <div class="fichier-papier" style={image() ? { width: `${image()!.w * echelle()}px`, height: `${image()!.h * echelle()}px` } : undefined}>
            <img
              src={props.src}
              alt={props.alt}
              draggable={false}
              onLoad={(e) => {
                const { naturalWidth: w, naturalHeight: h } = e.currentTarget;
                // Un SVG sans taille : le navigateur n'en donne pas toujours.
                setLue(w > 0 && h > 0 ? { w, h } : { w: 300, h: 150 });
                queueMicrotask(placer);
              }}
              onError={() => setIllisible(true)}
            />
            <Show when={props.annotable && image()}>
              <Zones f={f} tracee={trace.tracee()} />
            </Show>
            <Show when={image()}>{props.dessus}</Show>
          </div>
        </Show>
      </div>
    </>
  );
}
