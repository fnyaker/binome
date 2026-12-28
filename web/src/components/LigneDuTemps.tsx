// La ligne du temps (docs/reperes.md § 5) : une barre en bas du canevas, et le
// canevas tel qu'il était au moment choisi, en titres et en textes. Rien ne s'y
// change ; « Reprendre ce moment » l'écrit, comme un autre geste.

import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount, untrack } from "solid-js";
import { createStore, reconcile } from "solid-js/store";
import { Portal } from "solid-js/web";

import { actorColor } from "../api";
import { dateHeure } from "../dates";
import { etroite } from "../ecran";
import { empiler } from "../fenetres";
import type { Boite } from "../gestes";
import { retours } from "../retours";
import type { ProjectSync } from "../sync";
import { type ElementPasse, MARQUES, type Moment, VITESSES, type VuePassee, aJour, arrives, creerSuiveur, iconePassee, marques, phraseVue, prolonger, remonter, reunir, tempsApi } from "../temps";
import Icone from "./Icone";
import "../temps.css";
import { tr, trn } from "../langues/langue";

/** Le calme après un changement avant de compter ce qui est arrivé. */
const CALME_MS = 1000;

export default function LigneDuTemps(props: {
  sync: ProjectSync;
  canvasId: string;
  /** Le projet est archivé : le passé s'y regarde, sans y revenir. */
  archive: boolean;
  /** Le monde du canevas, où le passé se dessine à la place du présent. */
  monde: HTMLElement;
  /** Montre toutes ces boîtes. */
  onVoir: (boites: Boite[]) => void;
  /** Le canevas est revenu à ce moment. */
  onRepris: (texte: string) => void;
  onClose: () => void;
}) {
  const { sync } = props;
  const api = tempsApi(sync.projectId);

  // ---- S'ouvrir et se fermer ---------------------------------------------------

  const retour = untrack(etroite) ? retours.ouvrir(() => props.onClose()) : null;
  const fermer = () => (retour ? retour.fermer() : props.onClose());
  const avantFocus = document.activeElement as HTMLElement | null;
  let curseur!: HTMLInputElement;
  onMount(() => {
    const depiler = empiler(fermer);
    curseur.focus({ preventScroll: true });
    onCleanup(() => {
      depiler();
      retour?.retirer();
      // La barre du canevas ne se remontre qu'ensuite.
      setTimeout(() => avantFocus?.isConnected && document.activeElement === document.body && avantFocus.focus({ preventScroll: true }));
    });
  });

  // ---- Les moments ---------------------------------------------------------------

  const [moments, setMoments] = createSignal<Moment[]>([]);
  const [avant, setAvant] = createSignal<number | null>(null);
  const [perdus, setPerdus] = createSignal(false);
  const [rang, setRang] = createSignal(0);
  const [neufs, setNeufs] = createSignal(0);
  const [charge, setCharge] = createSignal(false);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const actuel = () => moments()[rang()] as Moment | undefined;
  const dernier = () => rang() >= moments().length - 1;

  // ---- Ce qu'on y voit -----------------------------------------------------------

  const [vue, setVue] = createSignal<{ id: number; v: VuePassee } | null>(null);
  // Par id : un élément qui ne change pas d'un moment à l'autre ne se redessine pas.
  const [passe, setPasse] = createStore<{ elements: ElementPasse[] }>({ elements: [] });
  const suivre = (canevas: string) =>
    creerSuiveur<VuePassee>({
      lire: (id) => api.vue(id, canevas),
      montrer: (id, v) => {
        setErreur(null);
        setVue({ id, v });
        // Des copies : le magasin y écrirait le moment suivant, que `suivre` garde.
        setPasse("elements", reconcile(v.elements.map((e) => ({ ...e })), { key: "id" }));
      },
      echec: (_, e) => {
        setLecture(false);
        setVue(null);
        setPasse("elements", []);
        setErreur(e.message);
      },
    });
  let suiveur = suivre(props.canvasId);
  createEffect(on(actuel, (m) => m && suiveur.aller(m.id)));

  /** Ce que cette page a écrit dans le document. */
  const pair = sync.doc.peerIdStr;
  const ecrits = () => sync.doc.oplogVersion().get(pair) ?? 0;

  /** Change avec le canevas : une réponse pour celui d'avant ne compte plus. */
  let tour = 0;
  const demander = async (depuis: number | undefined, recevoir: (p: Awaited<ReturnType<typeof api.page>>) => void) => {
    const mien = tour;
    const canevas = props.canvasId;
    try {
      const lire = () => remonter((a) => api.page(canevas, a, pair), depuis);
      // Le geste qu'on vient de faire compte, même encore en route.
      const p = await (depuis === undefined ? aJour(lire, ecrits) : lire());
      if (mien === tour) recevoir(p);
    } catch (e) {
      if (mien === tour) setErreur((e as Error).message);
    }
  };
  const ouvrir = async () => {
    setCharge(true);
    await demander(undefined, (p) => {
      setAvant(p.avant);
      setPerdus(p.perdus);
      setRang(Math.max(0, p.moments.length - 1));
      setMoments(p.moments);
    });
    setCharge(false);
  };
  createEffect(
    on(
      () => props.canvasId,
      (canevas) => {
        tour++;
        suiveur.arreter();
        suiveur = suivre(canevas);
        setLecture(false);
        setErreur(null);
        setVue(null);
        setPasse("elements", []);
        setMoments([]);
        setNeufs(0);
        void ouvrir();
      },
    ),
  );
  onCleanup(() => {
    tour++;
    suiveur.arreter();
  });
  const remonterEncore = async () => {
    setCharge(true);
    await demander(avant()!, (p) => {
      setAvant(p.avant);
      setPerdus(p.perdus);
      setRang((r) => r + p.moments.length);
      setMoments((l) => [...p.moments, ...l]);
    });
    setCharge(false);
  };

  // Les autres continuent pendant ce temps.
  let attente: ReturnType<typeof setTimeout> | undefined;
  const compterNeufs = () =>
    demander(undefined, (p) => {
      const l = prolonger(moments(), p.moments);
      if (l !== moments()) {
        suiveur.oublier(l.at(-1)!.id);
        setMoments(l);
      }
      setNeufs(arrives(l, p.moments));
    });
  onCleanup(
    sync.doc.subscribe(() => {
      clearTimeout(attente);
      attente = setTimeout(() => void compterNeufs(), CALME_MS);
    }),
  );
  onCleanup(() => clearTimeout(attente));
  const montrerNeufs = () =>
    demander(undefined, (p) => {
      // Le dernier connu a pu continuer.
      const d = moments().at(-1);
      if (d) suiveur.oublier(d.id);
      setMoments((l) => reunir(l, p.moments));
      setRang(moments().length - 1);
      setNeufs(0);
      curseur.focus({ preventScroll: true });
    });

  // ---- La lecture ----------------------------------------------------------------

  const [lecture, setLecture] = createSignal(false);
  const [vitesse, setVitesse] = createSignal<(typeof VITESSES)[number]>(VITESSES[0]);
  const aller = (r: number) => {
    setLecture(false);
    setRang(Math.max(0, Math.min(r, moments().length - 1)));
  };
  const lire = () => {
    if (lecture()) return void setLecture(false);
    if (dernier()) setRang(0);
    setLecture(true);
  };
  createEffect(() => {
    // Le suivant attend que celui-ci soit à l'écran.
    if (!lecture() || vue()?.id !== actuel()?.id) return;
    if (dernier()) return void setLecture(false);
    const t = setTimeout(() => setRang((r) => r + 1), vitesse().ms);
    onCleanup(() => clearTimeout(t));
  });

  // ---- Reprendre -----------------------------------------------------------------

  const [occupe, setOccupe] = createSignal(false);
  const raison = () =>
    sync.readOnly()
      ? tr("Projet en lecture seule : le passé se regarde, sans y revenir.")
      : props.archive
        ? tr("Projet archivé : le passé se regarde, sans y revenir.")
        : null;
  const reprenable = () => !raison() && !occupe() && vue()?.id === actuel()?.id && typeof vue()?.v.canevas === "string" && (!dernier() || neufs() > 0);
  const reprendre = async () => {
    const m = actuel()!;
    setLecture(false);
    setOccupe(true);
    setErreur(null);
    try {
      const { avant, apres } = await api.reprendre(m.id, props.canvasId);
      // Sans ids : reprendre en retire aussi, les attendre ne finirait pas.
      await sync.pose([], { avant, apres });
      props.onRepris(tr("Canevas remis au {date}.", { date: dateHeure(m.quand) }));
      fermer();
    } catch (e) {
      setErreur((e as Error).message);
    } finally {
      setOccupe(false);
    }
  };

  // La borne d'abord : le navigateur ramènerait la valeur à l'ancienne.
  createEffect(() => {
    curseur.max = String(Math.max(0, moments().length - 1));
    curseur.valueAsNumber = rang();
  });
  const traces = createMemo(() => marques(moments()));
  const largeur = () => Math.max(1, moments().length - 1);
  const dit = (m: Moment) => `${dateHeure(m.quand, true)} · ${m.auteur} · ${m.resume}`;

  return (
    <>
      <Portal mount={props.monde}>
        <div class="temps-monde">
          <For each={passe.elements}>
            {(e) => (
              <div
                class="temps-element"
                data-genre={e.genre}
                data-marque={e.marque ?? undefined}
                style={{ left: `${e.x}px`, top: `${e.y}px`, width: `${e.w}px`, height: `${e.h}px` }}
              >
                <Show when={e.marque}>{(m) => <span class="temps-marque">{MARQUES[m()]}</span>}</Show>
                <Icone nom={iconePassee(e)} taille={16} />
                <p>{e.texte}</p>
              </div>
            )}
          </For>
        </div>
      </Portal>
      <section class="temps" aria-label={tr("Revoir ce canevas")} aria-busy={charge()}>
        <div class="temps-haut">
          <Show
            when={actuel()}
            fallback={
              <p class="temps-quoi">
                {charge()
                  ? tr("Lecture de l'historique…")
                  : perdus()
                    ? tr("L'historique de ce canevas n'est plus gardé : il ne se revoit pas.")
                    : avant() !== null
                      ? tr("Rien de récent sur ce canevas.")
                      : tr("Rien ne s'est encore passé sur ce canevas.")}
              </p>
            }
          >
            {(m) => (
              <p class="temps-quoi">
                <span class="dot" aria-hidden="true" style={{ background: actorColor(m().auteurId) }} />
                <strong>{m().auteur}</strong>
                <span class="temps-resume" title={m().resume}>{m().resume}</span>
                <time class="mono" datetime={m().quand}>{dateHeure(m().quand)}</time>
              </p>
            )}
          </Show>
          <button class="small temps-reprendre" disabled={!reprenable()} title={raison() ?? (dernier() && neufs() === 0 ? tr("C'est le canevas d'aujourd'hui") : undefined)} onClick={() => void reprendre()}>
            <Icone nom="historique" taille={16} />
            {tr("Reprendre ce moment")}
          </button>
          <button class="icon temps-fermer" aria-label={tr("Revenir au présent")} title={tr("Revenir au présent (Échap)")} onClick={fermer}>
            <Icone nom="fermer" />
          </button>
        </div>
        <div class="temps-frise">
          <Show when={avant() !== null}>
            <button class="small temps-avant" disabled={charge()} onClick={() => void remonterEncore()}>{tr("Plus ancien")}</button>
          </Show>
          <div class="temps-piste">
            <svg viewBox={`0 0 ${largeur()} 1`} preserveAspectRatio="none" aria-hidden="true">
              <For each={traces()}>{(t) => <path d={t.trace} stroke={actorColor(t.auteurId)} />}</For>
            </svg>
            <input
              ref={curseur}
              type="range"
              aria-label={tr("Moment")}
              min={0}
              step={1}
              data-vide={moments().length === 0}
              aria-valuetext={actuel() ? dit(actuel()!) : undefined}
              onInput={(e) => aller(e.currentTarget.valueAsNumber)}
              onKeyDown={(e) => {
                if (e.key !== " ") return;
                e.preventDefault();
                if (moments().length > 1) lire();
              }}
            />
          </div>
        </div>
        <div class="temps-bas">
          <div class="temps-lecture" role="group" aria-label={tr("Lecture||rejouer le passé")}>
            <button class="icon" aria-label={tr("Moment précédent")} title={tr("Moment précédent")} disabled={rang() === 0} onClick={() => aller(rang() - 1)}>
              <span class="temps-arriere"><Icone nom="chevron" /></span>
            </button>
            <button class="icon" aria-label={lecture() ? tr("Mettre en pause") : tr("Lire||rejouer le passé")} title={lecture() ? tr("Mettre en pause (Espace)") : tr("Lire (Espace)||rejouer le passé")} disabled={moments().length < 2} onClick={lire}>
              <Icone nom={lecture() ? "pause" : "lecture"} />
            </button>
            <button class="icon" aria-label={tr("Moment suivant")} title={tr("Moment suivant")} disabled={dernier()} onClick={() => aller(rang() + 1)}>
              <Icone nom="chevron" />
            </button>
            <span class="temps-vitesses" role="radiogroup" aria-label={tr("Vitesse")}>
              <For each={VITESSES}>
                {(v) => (
                  <label>
                    <input type="radio" name="temps-vitesse" checked={vitesse() === v} onChange={() => setVitesse(v)} />
                    <span class="mono">{v.nom}</span>
                  </label>
                )}
              </For>
            </span>
          </div>
          <p class="temps-dit">
            <Show when={erreur()} fallback={<>{vue() && actuel() ? phraseVue(vue()!.v) : ""}</>}>
              {(t) => <span class="error" role="alert">{t()}</span>}
            </Show>
            <Show when={!erreur() && rang() === 0 && avant() === null && perdus() && moments().length > 0}>
              <span>{tr("L'historique d'avant n'est plus gardé.")}</span>
            </Show>
            <Show when={raison() && actuel()}>
              <span>{raison()}</span>
            </Show>
          </p>
          <span class="temps-neufs" role="status">
            <Show when={neufs() > 0}>
              {trn(neufs(), "{n} changement depuis", "{n} changements depuis")}
              <button class="small" onClick={() => void montrerNeufs()}>{tr("Montrer")}</button>
            </Show>
          </span>
          <button class="icon" aria-label={tr("Voir tout ce moment")} title={tr("Voir tout ce moment")} disabled={passe.elements.length === 0} onClick={() => props.onVoir([...passe.elements])}>
            <Icone nom="plein" />
          </button>
        </div>
      </section>
    </>
  );
}
