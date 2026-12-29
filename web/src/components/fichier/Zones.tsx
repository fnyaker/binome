// Tracer une zone sur une page ou une image, et voir celles qui y sont.

import { For, type JSX, Show, createEffect, createSignal, onCleanup, onMount } from "solid-js";

import { type Lieu, type Zone, zoneDe } from "../../annotations";
import type { ContexteFichier } from "./contexte";
import { defilerVers } from "./defiler";
import { Bouton } from "./Outils";
import { tr } from "../../langues/langue";

export function BoutonAnnoter(props: { f: ContexteFichier }) {
  const { annoter, annotable } = props.f;
  return (
    <Show when={annotable()}>
      <Bouton nom="crayon" libelle={tr("Annoter une zone")} actif={annoter.trace()} onClick={() => annoter.setTrace(!annoter.trace())} />
    </Show>
  );
}

/** Ce qu'il faut faire, tant que l'humain trace ; Échap en sort. */
export function InviteTrace(props: { f: ContexteFichier; tout: string; lieu: () => Lieu }) {
  const { annoter } = props.f;
  const Ligne = () => {
    const touche = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      e.preventDefault();
      e.stopPropagation();
      annoter.setTrace(false);
    };
    onMount(() => window.addEventListener("keydown", touche, true));
    onCleanup(() => window.removeEventListener("keydown", touche, true));
    return (
      <p class="code-avis" role="status">
        <span>{tr("Trace un cadre autour de ce que tu veux annoter.")}</span>
        <span class="code-avis-gestes">
          <button class="court" onClick={() => void annoter.commencer(props.lieu())}>
            {props.tout}
          </button>
          <button class="court" onClick={() => annoter.setTrace(false)}>{tr("Annuler")}</button>
        </span>
      </p>
    );
  };
  return (
    <Show when={annoter.trace()}>
      <Ligne />
    </Show>
  );
}

interface Tracee {
  page?: number;
  zone: Zone | null;
}

/** Le geste qui trace ; `cadre` : la page ou l'image sous le pointeur. */
export function creerTrace(f: ContexteFichier, cadre: (e: PointerEvent) => { el: HTMLElement; page?: number } | null) {
  const [tracee, setTracee] = createSignal<Tracee | null>(null);
  let depart: { boite: DOMRect; page?: number; x: number; y: number } | null = null;
  const point = (e: PointerEvent, b: DOMRect) => ({ x: (e.clientX - b.left) / b.width, y: (e.clientY - b.top) / b.height });
  const fin = () => {
    depart = null;
    setTracee(null);
  };
  return {
    tracee,
    appui(e: PointerEvent): boolean {
      if (!f.annoter.trace()) return false;
      const c = e.button === 0 ? cadre(e) : null;
      if (!c) return true;
      const boite = c.el.getBoundingClientRect();
      depart = { boite, page: c.page, ...point(e, boite) };
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
      e.preventDefault();
      return true;
    },
    trait(e: PointerEvent) {
      if (depart) setTracee({ page: depart.page, zone: zoneDe(depart, point(e, depart.boite)) });
    },
    lache() {
      const t = tracee();
      fin();
      if (t?.zone) void f.annoter.commencer({ ...(t.page && { page: t.page }), zone: t.zone });
    },
    fin,
  };
}

const place = ([x, y, w, h]: Zone): JSX.CSSProperties => ({
  left: `${x * 100}%`,
  top: `${y * 100}%`,
  width: `${w * 100}%`,
  height: `${h * 100}%`,
});

const montrer = (zone: HTMLElement) => {
  const scene = zone.closest<HTMLElement>(".fichier-scene");
  if (scene) defilerVers(scene, zone, "proche");
};

/** Les zones annotées d'une page (ou de l'image), et celle qui se trace. */
export function Zones(props: { f: ContexteFichier; page?: number; tracee: Tracee | null }) {
  const { annoter } = props.f;
  const ici = () =>
    props.f.source()
      ? []
      : annoter
          .liste()
          .filter((a) => a.ou.zone && a.ou.page === props.page && (a.etat === "ouverte" || annoter.choisie() === a.id));
  const enCours = () => {
    const t = props.tracee ?? (annoter.brouillon()?.ou as Tracee | undefined);
    return t?.zone && t.page === props.page ? t.zone : null;
  };
  return (
    <div class="fichier-zones">
      <For each={ici()}>
        {(a) => (
          <button
            class="fichier-zone"
            classList={{ choisie: annoter.choisie() === a.id, resolue: a.etat === "resolue" }}
            style={place(a.ou.zone!)}
            title={a.texte}
            aria-label={tr("Annotation : {texte}", { texte: a.texte })}
            ref={(e) => {
              createEffect(() => annoter.choisie() === a.id && queueMicrotask(() => montrer(e)));
            }}
            onClick={() => annoter.choisir(a, false)}
          />
        )}
      </For>
      <Show when={enCours()}>{(z) => <span class="fichier-zone tracee" style={place(z())} />}</Show>
    </div>
  );
}
