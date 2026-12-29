// La zone d'une retouche, posée sur l'image : on la trace, on la déplace, on la
// tire par un coin. Au clavier, elle se règle en pour cent.

import { For, type JSX } from "solid-js";

import { CHAMPS_ZONE, type Point, type Zone, coinOppose, enPourCent, glisser, poserChamp, tracer } from "../../image";
import { Nombre } from "../Champs";
import { tr } from "../../langues/langue";

const place = ([x, y, w, h]: Zone): JSX.CSSProperties => ({
  left: `${x * 100}%`,
  top: `${y * 100}%`,
  width: `${w * 100}%`,
  height: `${h * 100}%`,
});

export default function CadreZone(props: {
  zone: Zone;
  /** Largeur sur hauteur, en parts de l'image ; `null` : libre. */
  rapport: number | null;
  /** Assombrir ce qui sera coupé. */
  coupe: boolean;
  /** `null` : le geste est abandonné. */
  onBouge: (z: Zone | null) => void;
  onPose: (z: Zone) => void;
}) {
  let cadre!: HTMLDivElement;
  let geste: ((p: Point) => Zone | null) | null = null;
  let derniere: Zone | null = null;
  const point = (e: PointerEvent): Point => {
    const b = cadre.getBoundingClientRect();
    return { x: (e.clientX - b.left) / b.width, y: (e.clientY - b.top) / b.height };
  };
  const appui = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    cadre.setPointerCapture(e.pointerId);
    const cible = e.target as HTMLElement;
    const [depart, zone, rapport] = [point(e), props.zone, props.rapport];
    if (cible.dataset.coin) {
      const ancre = coinOppose(zone, Number(cible.dataset.coin));
      geste = (p) => tracer(ancre, p, rapport);
    } else if (cible !== cadre) geste = (p) => glisser(zone, p.x - depart.x, p.y - depart.y);
    else geste = (p) => tracer(depart, p, rapport);
  };
  const trait = (e: PointerEvent) => {
    const z = geste?.(point(e));
    if (z) props.onBouge((derniere = z));
  };
  const fin = (garder: boolean) => {
    if (derniere && garder) props.onPose(derniere);
    else if (derniere) props.onBouge(null);
    geste = derniere = null;
  };
  return (
    <div
      ref={cadre}
      class="image-cadre"
      data-dessin
      onPointerDown={appui}
      onPointerMove={trait}
      onPointerUp={() => fin(true)}
      onPointerCancel={() => fin(false)}
      onDblClick={(e) => e.stopPropagation()}
    >
      <div class="image-zone" classList={{ coupe: props.coupe }} style={place(props.zone)}>
        <For each={[0, 1, 2, 3]}>{(c) => <i class="image-coin" data-coin={c} />}</For>
      </div>
    </div>
  );
}

/** La zone en quatre champs, pour le clavier et les réglages fins. */
export function ChampsZone(props: { zone: Zone; onPose: (z: Zone) => void }) {
  return (
    <div class="image-champs" role="group" aria-label={tr("La zone, en pour cent de l'image")}>
      <For each={CHAMPS_ZONE}>
        {(c, i) => (
          <label>
            {c.nom} (%)
            <Nombre min={0} max={100} pas={0.1} valeur={enPourCent(props.zone[i()])} onChange={(n) => props.onPose(poserChamp(props.zone, i(), n))} />
          </label>
        )}
      </For>
    </div>
  );
}
