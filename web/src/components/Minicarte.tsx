// La minicarte (docs/reperes.md § 2) : tout le canevas en petit, la vue en
// cadre. Cliquer ou glisser y déplace la vue ; les flèches aussi.

import { createMemo, createSignal } from "solid-js";

import { type Elements, boiteDe, estCadre } from "../cadres";
import type { Boite, Point } from "../gestes";
import { TAILLE, bornes, pousser, tracer, versMonde } from "../minicarte";
import { tr } from "../langues/langue";

export default function Minicarte(props: {
  elements: Elements;
  /** Les éléments visibles du canevas ouvert. */
  ids: string[];
  vue: Boite;
  /** Met ce point au milieu de la vue. */
  onAller: (p: Point) => void;
  onToutVoir: () => void;
  /** On la tient : elle reste, même si tout tient maintenant dans la vue. */
  onTenir: (tenue: boolean) => void;
}) {
  // Un tracé ne se redessine que si une place change, pas quand la vue bouge.
  const boites = (cadres: boolean) =>
    props.ids
      .map((id) => props.elements[id])
      .filter((e) => e && estCadre(e) === cadres)
      .map(boiteDe);
  const [cadres, cartes] = [true, false].map((c) => createMemo(() => tracer(boites(c))));
  // Tenue, elle ne se recadre pas sous le pointeur.
  const [figees, figer] = createSignal<Boite | null>(null);
  const b = createMemo(() => figees() ?? bornes([...boites(true), ...boites(false)], props.vue));
  /** De quoi garder sous le pointeur le point du cadre qu'on a saisi. */
  let ecart: Point = { x: 0, y: 0 };
  const sousPointeur = (e: PointerEvent & { currentTarget: Element }) => {
    const r = e.currentTarget.getBoundingClientRect();
    return versMonde(b(), e.clientX - r.left, e.clientY - r.top);
  };
  const bouger = (e: PointerEvent & { currentTarget: Element }) => {
    if (!figees()) return;
    const p = sousPointeur(e);
    props.onAller({ x: p.x + ecart.x, y: p.y + ecart.y });
  };
  const lacher = () => {
    figer(null);
    props.onTenir(false);
  };
  return (
    <svg
      class="minicarte"
      role="application"
      aria-label={tr("Minicarte : les flèches déplacent la vue, Début montre tout")}
      tabindex="0"
      width={TAILLE.w}
      height={TAILLE.h}
      viewBox={`${b().x} ${b().y} ${b().w} ${b().h}`}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        const p = sousPointeur(e);
        const v = props.vue;
        const dedans = p.x >= v.x && p.x <= v.x + v.w && p.y >= v.y && p.y <= v.y + v.h;
        ecart = dedans ? { x: v.x + v.w / 2 - p.x, y: v.y + v.h / 2 - p.y } : { x: 0, y: 0 };
        e.currentTarget.setPointerCapture(e.pointerId);
        figer(b());
        props.onTenir(true);
        bouger(e);
      }}
      onPointerMove={bouger}
      onPointerUp={lacher}
      onPointerCancel={lacher}
      on:keydown={(e) => {
        const p = pousser(props.vue, e.key);
        if (!p && e.key !== "Home") return;
        e.preventDefault();
        // Sinon le canevas pousserait aussi les éléments choisis.
        e.stopPropagation();
        if (p) props.onAller(p);
        else props.onToutVoir();
      }}
    >
      <path class="minicarte-cadres" d={cadres()} />
      <path class="minicarte-cartes" d={cartes()} />
      <rect class="minicarte-vue" x={props.vue.x} y={props.vue.y} width={props.vue.w} height={props.vue.h} />
    </svg>
  );
}
