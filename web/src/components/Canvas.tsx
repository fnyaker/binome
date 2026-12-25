import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount } from "solid-js";

import { type ModeleInfo, actorColor, api } from "../api";
import { MODES_RESEAU_CARTES, type ModeReseau, modeCanevas } from "../cartes/droits";
import { TYPES } from "../cartes/liste";
import { doigt, etroite } from "../ecran";
import { fichiersDe, imagesDe, nomCollage, placesDepot, porteDesFichiers } from "../fichiers";
import { CAMERA_DEPART, type Camera, type Point, creerGestes, toutVoir, zoomer } from "../gestes";
import { type AgentNomme, libelleObservation, observationsDe } from "../notifier";
import * as S from "../schema";
import { ProjectSync } from "../sync";
import Bibliotheque from "./Bibliotheque";
import { apercuDe } from "../apercu";
import { estNavigateur } from "../navigateur";
import ApercuVue from "./ApercuVue";
import NavigateurVue from "./NavigateurVue";
import CarteVue from "./CarteVue";
import Chemin from "./Chemin";
import EditeurCarte from "./EditeurCarte";
import NotifierAgent from "./NotifierAgent";
import ReglagesCarte from "./ReglagesCarte";
import { creerListeModeles } from "./listeModeles";

// Une caméra par canevas, conservée quand on navigue entre canevas.
const cameras = new Map<string, Camera>();

export default function Canvas(props: {
  sync: ProjectSync;
  canvasId: string;
  onNavigate: (id: string) => void;
  /** Sélection, tenue par ProjectView (partagée avec « Demander à l'agent »). */
  selected: string | null;
  onSelect: (id: string | null) => void;
  /** Joindre la sélection à un message pour un agent. */
  onAsk: () => void;
  /** Les agents du projet (bouton « Notifier l'agent », marques « observé par »). */
  agents: AgentNomme[];
  /** Le réseau des cartes du projet (ou de l'application) : celui des canevas
   * qui ne le règlent pas (docs/cartes.md § 6). */
  reseauDefaut: ModeReseau;
  /** Sur téléphone : ouvre un élément en plein écran, dans la vue Cartes. */
  onOuvrir: (id: string) => void;
}) {
  const { sync } = props;
  const st = sync.state;
  let viewport!: HTMLDivElement;

  const [cam, setCam] = createSignal<Camera>(CAMERA_DEPART);
  const selected = () => props.selected;
  const [focusId, setFocusId] = createSignal<string | null>(null);
  // La carte agrandie à la taille du canevas, en plein écran ou non (docs/cartes.md § 14).
  const [agrandie, setAgrandie] = createSignal<string | null>(null);
  const [survol, setSurvol] = createSignal(false);
  const [avisDepot, setAvisDepot] = createSignal<string | null>(null);

  /** La caméra qui montre tout le canevas. */
  const ensemble = () => {
    const r = viewport.getBoundingClientRect();
    return toutVoir(ids().map((id) => st.elements[id]), r.width, r.height);
  };

  // Changement de canevas : on restaure sa caméra et on annonce sa présence.
  createEffect(
    on(
      () => props.canvasId,
      (id, prev) => {
        if (prev) cameras.set(prev, cam());
        // Un téléphone commence par la vue d'ensemble.
        setCam(cameras.get(id) ?? (etroite() ? ensemble() : CAMERA_DEPART));
        props.onSelect(null);
        reduire();
        sync.presence({ canvas: id, selected: null });
      },
    ),
  );

  const ids = createMemo(() =>
    Object.keys(st.elements).filter((id) => st.elements[id].canvas === props.canvasId),
  );
  const cursors = createMemo(() =>
    Object.values(sync.peers()).filter(
      (p) => p.state?.canvas === props.canvasId && p.state.x !== undefined,
    ),
  );
  const selectionColor = (id: string) =>
    Object.values(sync.peers()).find((p) => p.state?.canvas === props.canvasId && p.state.selected === id)
      ?.actor;

  // ---- Coordonnées --------------------------------------------------------

  const toWorld = (clientX: number, clientY: number) => {
    const r = viewport.getBoundingClientRect();
    const c = cam();
    return { x: (clientX - r.left - c.x) / c.z, y: (clientY - r.top - c.y) / c.z };
  };
  const viewCenter = () => {
    const r = viewport.getBoundingClientRect();
    return toWorld(r.left + r.width / 2, r.top + r.height / 2);
  };

  // ---- Pan, zoom, création ----------------------------------------------

  const isBackground = (t: EventTarget | null) =>
    t instanceof HTMLElement && (t === viewport || t.classList.contains("world"));

  let pan: { x: number; y: number; cx: number; cy: number } | null = null;
  const onPointerDown = (e: PointerEvent) => {
    if (e.pointerType === "touch") return; // voir « Au doigt »
    if (!isBackground(e.target) || e.button !== 0) return;
    (document.activeElement as HTMLElement | null)?.blur();
    select(null);
    pan = { x: e.clientX, y: e.clientY, cx: cam().x, cy: cam().y };
    viewport.setPointerCapture(e.pointerId);
  };
  const onPointerMove = (e: PointerEvent) => {
    if (pan) {
      setCam({ ...cam(), x: pan.cx + e.clientX - pan.x, y: pan.cy + e.clientY - pan.y });
    }
    const w = toWorld(e.clientX, e.clientY);
    sync.presence({ canvas: props.canvasId, x: Math.round(w.x), y: Math.round(w.y) });
  };
  const onPointerUp = () => (pan = null);

  const onWheel = (e: WheelEvent) => {
    e.preventDefault();
    if (agrandie()) return;
    const c = cam();
    const r = viewport.getBoundingClientRect();
    setCam(zoomer(c, e.clientX - r.left, e.clientY - r.top, c.z * Math.exp(-e.deltaY * 0.0015)));
  };

  // ---- Au doigt (docs/telephone.md) ---------------------------------------

  // « Déplacer » : l'élément choisi suit le doigt sans appui long.
  const [deplacer, setDeplacer] = createSignal(false);
  // L'élément que tient le doigt.
  const [saisi, setSaisi] = createSignal<string | null>(null);
  let parDoigt = false;
  let taille = false;
  const gestes = creerGestes({
    camera: cam,
    poserCamera: setCam,
    saisir: (id) => {
      setSaisi(id);
      navigator.vibrate?.(10);
      return { bouger: tenir(sync, id, taille ? "resize" : "move", () => cam().z), finir: () => setSaisi(null) };
    },
  });
  const elementDe = (t: EventTarget | null) => (t as Element).closest<HTMLElement>(".element")?.dataset.id ?? null;
  const auDoigt = (f: (e: PointerEvent, p: Point) => void) => (e: PointerEvent) => {
    if (e.pointerType !== "touch" || agrandie()) return;
    const r = viewport.getBoundingClientRect();
    f(e, { x: e.clientX - r.left, y: e.clientY - r.top });
  };
  const doigtPose = auDoigt((e, p) => {
    // Dans un champ en cours de saisie, l'appui long choisit du texte.
    const id = e.target === document.activeElement ? null : elementDe(e.target);
    const choisi = deplacer() && id === selected();
    taille = choisi && (e.target as Element).classList.contains("resize");
    gestes.poser(e.pointerId, p, id, choisi);
  });
  const doigtBouge = auDoigt((e, p) => gestes.bouger(e.pointerId, p));
  const doigtLeve = (e: PointerEvent) => gestes.lever(e.pointerId);
  // Un appui choisit l'élément ; ses champs et ses boutons répondent ensuite
  // (styles.css) : rien ne change sous un doigt qui se promène.
  const onClick = (e: MouseEvent) => {
    if (!parDoigt || agrandie() || gestes.aBouge()) return;
    const id = elementDe(e.target);
    if (id ? id === selected() : !isBackground(e.target)) return;
    if (!id) (document.activeElement as HTMLElement | null)?.blur();
    select(id);
  };
  createEffect(on(selected, () => setDeplacer(false)));
  const choisie = () => !!selected() && !!st.elements[selected()!];
  const zoomerAuCentre = (facteur: number) => {
    const r = viewport.getBoundingClientRect();
    setCam(zoomer(cam(), r.width / 2, r.height / 2, cam().z * facteur, 0.1));
  };

  const addNote = (x: number, y: number) => {
    let id = "";
    sync.edit((d) => (id = S.createNote(d, props.canvasId, x, y)), "nouvelle note");
    setFocusId(id);
    select(id);
  };
  const onDblClick = (e: MouseEvent) => {
    if (!isBackground(e.target)) return;
    const w = toWorld(e.clientX, e.clientY);
    addNote(w.x - 110, w.y - 20);
  };
  const addSubcanvas = () => {
    const c = viewCenter();
    sync.edit(
      (d) => S.createSubcanvas(d, props.canvasId, "Sous-canevas", c.x - 110, c.y - 65),
      "nouveau sous-canevas",
    );
  };

  // ---- Cartes ---------------------------------------------------------------

  const [codeDe, setCodeDe] = createSignal<string | null>(null);
  const addCarte = () => {
    const c = viewCenter();
    let id = "";
    sync.edit((d) => (id = S.createCarte(d, props.canvasId, c.x - S.CARTE_LARGEUR / 2, c.y - S.CARTE_HAUTEUR / 2)), "nouvelle carte");
    select(id);
    setCodeDe(id);
  };
  const [modeles, relireModeles] = creerListeModeles(sync);
  const [bibliotheque, setBibliotheque] = createSignal(false);
  const [reglagesDe, setReglagesDe] = createSignal<string | null>(null);
  const poserModele = async (m: ModeleInfo) => {
    const c = viewCenter();
    const place = m.canevas ? c : { x: c.x - m.largeur / 2, y: c.y - m.hauteur / 2 };
    const { elements } = await api.modeles.poser(sync.projectId, m, { canevas: props.canvasId, ...place });
    setBibliotheque(false);
    select(elements[0] ?? null);
  };
  const reseauDuCanevas = () => st.canvases[props.canvasId]?.cardNetwork ?? "";
  const reseauEffectif = () => modeCanevas(st.canvases, props.canvasId, props.reseauDefaut);
  const reglerReseau = (mode: string) =>
    sync.edit((d) => S.setCardNetwork(d, props.canvasId, mode || null), "réseau des cartes");

  // ---- Agrandir, plein écran ----------------------------------------------

  /** La carte revient à sa taille ; le plein écran, s'il y en a, se ferme. */
  function reduire() {
    setAgrandie(null);
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
  }
  const basculerAgrandie = (id: string) => (agrandie() === id ? reduire() : setAgrandie(id));
  const pleinEcran = (id: string) => {
    setAgrandie(id);
    // Le canevas passe en plein écran, la carte agrandie l'occupe tout entier.
    viewport.requestFullscreen?.().catch(() => {});
  };
  // Le navigateur ferme lui-même le plein écran à Échap : la carte revient à sa taille.
  const surPleinEcran = () => {
    if (!document.fullscreenElement) setAgrandie(null);
  };
  // La carte agrandie disparaît (supprimée, déplacée ailleurs) : on n'agrandit plus rien.
  createEffect(() => {
    const id = agrandie();
    if (id && !ids().includes(id)) reduire();
  });

  // ---- Déposer, coller ------------------------------------------------------

  /** Copie les fichiers dans le dossier de travail, une carte chacun, en cascade à partir de (x, y). */
  const deposer = (fichiers: File[], x: number, y: number, nom: (f: File) => string = (f) => f.name) => {
    const places = placesDepot(x, y, fichiers.length);
    setAvisDepot(null);
    fichiers.forEach((f, i) => {
      api
        .deposer(sync.projectId, f, nom(f), { canevas: props.canvasId, ...places[i] })
        .catch((e: Error) => setAvisDepot(`${nom(f)} : ${e.message}`));
    });
  };
  const onDragOver = (e: DragEvent) => {
    if (!porteDesFichiers(e.dataTransfer)) return;
    e.preventDefault();
    e.dataTransfer!.dropEffect = "copy";
    setSurvol(true);
  };
  const onDragLeave = (e: DragEvent) => {
    if (!(e.relatedTarget instanceof Node && viewport.contains(e.relatedTarget))) setSurvol(false);
  };
  const onDrop = (e: DragEvent) => {
    setSurvol(false);
    if (!porteDesFichiers(e.dataTransfer)) return;
    e.preventDefault();
    const w = toWorld(e.clientX, e.clientY);
    deposer(fichiersDe(e.dataTransfer), w.x, w.y);
  };

  const select = (id: string | null) => {
    props.onSelect(id);
    sync.presence({ selected: id });
  };

  // Une saisie (champ, éditeur de code) ou une fenêtre garde ses touches.
  const enSaisie = () => {
    const actif = document.activeElement as HTMLElement | null;
    return (
      ["INPUT", "TEXTAREA", "SELECT"].includes((actif?.tagName ?? "").toUpperCase()) ||
      !!actif?.isContentEditable ||
      !!actif?.closest('[role="dialog"]')
    );
  };
  // Une image collée hors d'un champ va dans le canevas, au centre de la vue.
  const onPaste = (e: ClipboardEvent) => {
    if (enSaisie()) return;
    const images = imagesDe(e.clipboardData);
    if (images.length === 0) return;
    e.preventDefault();
    const c = viewCenter();
    deposer(images, c.x, c.y, nomCollage);
  };

  const onKey = (e: KeyboardEvent) => {
    const editing = enSaisie();
    if (e.key === "Escape" && agrandie() && !document.querySelector('[role="dialog"]')) {
      e.preventDefault();
      reduire();
      return;
    }
    const id = selected();
    if (!editing && id && (e.key === "Delete" || e.key === "Backspace")) {
      e.preventDefault();
      sync.edit((d) => S.removeElement(d, id), "suppression");
      select(null);
    }
  };
  onMount(() => {
    viewport.addEventListener("wheel", onWheel, { passive: false });
    // En capture : un geste commence où que tombe le doigt, élément compris.
    viewport.addEventListener("pointerdown", (e) => (parDoigt = e.pointerType === "touch"), true);
    viewport.addEventListener("pointerdown", doigtPose, true);
    viewport.addEventListener("pointermove", doigtBouge, true);
    viewport.addEventListener("pointerup", doigtLeve, true);
    viewport.addEventListener("pointercancel", doigtLeve, true);
    // Sinon un champ de texte ferait défiler le sien, malgré `touch-action`.
    viewport.addEventListener("touchmove", (e) => !agrandie() && e.preventDefault(), { passive: false });
    window.addEventListener("keydown", onKey);
    window.addEventListener("paste", onPaste);
    document.addEventListener("fullscreenchange", surPleinEcran);
  });
  onCleanup(() => {
    cameras.set(props.canvasId, cam());
    window.removeEventListener("keydown", onKey);
    window.removeEventListener("paste", onPaste);
    document.removeEventListener("fullscreenchange", surPleinEcran);
  });

  // ---- Rendu ----------------------------------------------------------------

  return (
    <div class="canvas-area">
      <div class="toolbar">
        <Chemin sync={sync} canvasId={props.canvasId} onNavigate={props.onNavigate} />
        <Observations sync={sync} cible={{ canvas: props.canvasId }} agents={props.agents} prefixe="canevas " />
        {/* Sur téléphone, la vue ne bouge pas quand cette ligne paraît : la barre est en bas. */}
        <Show when={etroite() ? choisie() : doigt()}>
          <div class="gestes-element" role="group" aria-label="Élément choisi">
            <Show when={etroite()}>
              <button onClick={() => props.onOuvrir(selected()!)}>Ouvrir</button>
            </Show>
            <button aria-pressed={deplacer()} disabled={!choisie()} onClick={() => setDeplacer((d) => !d)}>
              Déplacer
            </button>
          </div>
        </Show>
        <div class="tools">
          <NotifierAgent sync={sync} agents={props.agents} />
          <button onClick={() => { const c = viewCenter(); addNote(c.x - 110, c.y - 70); }}>+ Note</button>
          <button onClick={addSubcanvas}>+ Sous-canevas</button>
          <button onClick={addCarte}>+ Carte</button>
          <button onClick={() => setBibliotheque(true)}>+ Modèle</button>
          <label class="reseau-cartes small">
            Réseau des cartes
            <select value={reseauDuCanevas()} onChange={(e) => reglerReseau(e.currentTarget.value)}>
              <option value="">hérité</option>
              <For each={MODES_RESEAU_CARTES}>{(m) => <option value={m.valeur}>{m.libelle}</option>}</For>
            </select>
          </label>
          <Show when={reseauEffectif() === "all"}>
            <span class="observed-tag" title="Toutes les cartes de ce canevas joignent les origines de leur manifeste.">
              Réseau des cartes : libre
            </span>
          </Show>
          {/* Toujours là : s'il apparaissait avec la sélection, la barre passerait
              à la ligne et le canevas bougerait sous un clic en cours. */}
          <button
            class="ask-agent"
            aria-label="Demander à l'agent"
            disabled={!selected() || !st.elements[selected()!]}
            onClick={props.onAsk}
          >
            Demander à l'agent
          </button>
          <Show
            when={etroite() || doigt()}
            fallback={
              <button class="ghost mono" title="Recentrer" onClick={() => setCam(CAMERA_DEPART)}>
                {Math.round(cam().z * 100)} %
              </button>
            }
          >
            {/* Sans clavier, pas de Ctrl+Z. */}
            <button onClick={() => sync.undo.undo()}>Annuler</button>
            <button onClick={() => sync.undo.redo()}>Rétablir</button>
          </Show>
        </div>
      </div>

      <div
        ref={viewport}
        class="viewport"
        classList={{ agrandi: !!agrandie(), survol: survol() }}
        style={{
          "background-position": `${cam().x}px ${cam().y}px`,
          "background-size": `${24 * cam().z}px ${24 * cam().z}px`,
        }}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onDblClick={onDblClick}
        onClick={onClick}
        onContextMenu={(e) => parDoigt && !agrandie() && e.preventDefault()}
        onDragOver={onDragOver}
        onDragLeave={onDragLeave}
        onDrop={onDrop}
      >
        <div
          class="world"
          style={{ transform: agrandie() ? "none" : `translate(${cam().x}px, ${cam().y}px) scale(${cam().z})` }}
        >
          <For each={ids()}>
            {(id) => (
              <Element
                sync={sync}
                id={id}
                zoom={cam().z}
                selected={selected() === id}
                saisi={saisi() === id}
                deplacable={deplacer() && selected() === id}
                remote={selectionColor(id)}
                autofocus={focusId() === id}
                onSelect={() => select(id)}
                onEnter={props.onNavigate}
                agents={props.agents}
                onCode={() => setCodeDe(id)}
                onReglages={() => setReglagesDe(id)}
                modeles={modeles.latest ?? []}
                agrandie={agrandie() === id}
                onAgrandir={() => basculerAgrandie(id)}
                onPleinEcran={() => pleinEcran(id)}
                onEchap={reduire}
              />
            )}
          </For>
          <For each={cursors()}>
            {(p) => (
              <div
                class="cursor"
                style={{
                  transform: `translate(${p.state!.x}px, ${p.state!.y}px) scale(${1 / cam().z})`,
                  "--c": actorColor(p.actor.id),
                }}
              >
                <svg width="16" height="16" viewBox="0 0 16 16">
                  <path d="M1 1 L14 7 L8 8.5 L6 14 Z" fill="var(--c)" stroke="var(--ground)" stroke-width="1" />
                </svg>
                <span class="cursor-name">{p.actor.name}</span>
              </div>
            )}
          </For>
        </div>
        <Show when={ids().length === 0}>
          <div class="empty-hint">
            {doigt()
              ? "« + Note » pose une première note."
              : "Double-clique n'importe où pour poser une note, ou dépose un fichier."}
          </div>
        </Show>
        <Show when={(etroite() || doigt()) && !agrandie()}>
          <div class="boutons-zoom" role="group" aria-label="Vue">
            <button aria-label="Agrandir la vue" onClick={() => zoomerAuCentre(1.5)}>+</button>
            <button aria-label="Réduire la vue" onClick={() => zoomerAuCentre(1 / 1.5)}>−</button>
            <button aria-label="Tout voir" onClick={() => setCam(ensemble())}>
              <svg width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
                <path d="M2 6V2h4M12 2h4v4M16 12v4h-4M6 16H2v-4" />
              </svg>
            </button>
          </div>
        </Show>
        <Show when={avisDepot()}>
          <p class="avis-depot error small" role="alert">
            {avisDepot()}
            <button class="icon" aria-label="Fermer" onClick={() => setAvisDepot(null)}>
              ×
            </button>
          </p>
        </Show>
      </div>
      <Show when={bibliotheque()}>
        <Bibliotheque
          projet={sync.projectId}
          modeles={modeles.latest ?? []}
          onPoser={poserModele}
          onChange={relireModeles}
          onClose={() => setBibliotheque(false)}
        />
      </Show>
      <Show when={reglagesDe() && st.elements[reglagesDe()!] && reglagesDe()} keyed>
        {(id) => (
          <ReglagesCarte
            sync={sync}
            id={id}
            modeles={modeles.latest ?? []}
            agents={props.agents}
            onChange={relireModeles}
            onClose={() => setReglagesDe(null)}
          />
        )}
      </Show>
      <Show when={codeDe() && st.elements[codeDe()!]}>
        <EditeurCarte sync={sync} id={codeDe()!} onClose={() => setCodeDe(null)} />
      </Show>
    </div>
  );
}

/** Déplace ou redimensionne un élément selon le chemin du pointeur, en pixels :
 * une écriture par image au plus. */
function tenir(sync: ProjectSync, id: string, mode: "move" | "resize", zoom: () => number) {
  const { x, y, w, h } = sync.state.elements[id];
  let frame = 0;
  let next = { x: 0, y: 0 };
  return (dx: number, dy: number) => {
    next = { x: dx / zoom(), y: dy / zoom() };
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      sync.edit((d) =>
        mode === "move" ? S.moveElement(d, id, x + next.x, y + next.y) : S.resizeElement(d, id, w + next.x, h + next.y),
      );
    });
  };
}

function Element(props: {
  sync: ProjectSync;
  id: string;
  zoom: number;
  selected: boolean;
  /** Tenu par un doigt. */
  saisi: boolean;
  /** « Déplacer » est allumé : le coin qui redimensionne se montre au doigt. */
  deplacable: boolean;
  remote?: { id: string; name: string };
  autofocus: boolean;
  onSelect: () => void;
  onEnter: (canvas: string) => void;
  agents: AgentNomme[];
  onCode: () => void;
  onReglages: () => void;
  modeles: ModeleInfo[];
  agrandie: boolean;
  onAgrandir: () => void;
  onPleinEcran: () => void;
  onEchap: () => void;
}) {
  const { sync } = props;
  const el = () => sync.state.elements[props.id];
  const setText = (v: string) =>
    sync.edit((d) => S.childText(d, "elements", props.id, "text").update(v));

  const drag = (e: PointerEvent, mode: "move" | "resize") => {
    // Une carte agrandie ne se déplace ni ne se redimensionne ; au doigt, c'est le canevas qui décide.
    if (e.button !== 0 || props.agrandie || e.pointerType === "touch") return;
    e.preventDefault();
    e.stopPropagation();
    props.onSelect();
    const start = { x: e.clientX, y: e.clientY };
    const bouger = tenir(sync, props.id, mode, () => props.zoom);
    const target = e.currentTarget as HTMLElement;
    target.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => bouger(ev.clientX - start.x, ev.clientY - start.y);
    const up = () => {
      target.removeEventListener("pointermove", move);
      target.removeEventListener("pointerup", up);
    };
    target.addEventListener("pointermove", move);
    target.addEventListener("pointerup", up);
  };

  // Une note qu'on vient de poser reçoit le focus pour qu'on y écrive tout de suite.
  let textarea: HTMLTextAreaElement | undefined;
  createEffect(() => {
    if (props.autofocus) requestAnimationFrame(() => textarea?.focus());
  });

  const remove = () => sync.edit((d) => S.removeElement(d, props.id), "suppression");
  const inside = () => {
    const t = el()?.target;
    return t ? Object.values(sync.state.elements).filter((e) => e.canvas === t).length : 0;
  };

  return (
    <Show when={el()}>
      <div
        class={`element ${el().kind}`}
        data-id={props.id}
        classList={{ selected: props.selected, agrandie: props.agrandie, saisi: props.saisi, deplacable: props.deplacable }}
        // Agrandie, la carte garde sa place dans le canevas mais en occupe tout le cadre.
        style={
          props.agrandie
            ? { "--remote": "transparent" }
            : {
                transform: `translate(${el().x}px, ${el().y}px)`,
                width: `${el().w}px`,
                height: `${el().h}px`,
                "--remote": props.remote ? actorColor(props.remote.id) : "transparent",
              }
        }
        onPointerDown={(e) => {
          e.stopPropagation();
          if (e.pointerType !== "touch") props.onSelect();
        }}
      >
        <Show when={props.remote}>
          <span class="remote-tag">
            <span class="dot" aria-hidden="true" style={{ background: actorColor(props.remote!.id) }} />
            {props.remote!.name}
          </span>
        </Show>
        <Observations sync={sync} cible={{ element: props.id }} agents={props.agents} prefixe="" />
        <div
          class="handle"
          onPointerDown={(e) => drag(e, "move")}
          onDblClick={() => el().target && props.onEnter(el().target!)}
        >
          <span class="etiquette">{TYPES[el().kind] ?? TYPES.note}</span>
          <Show when={el().kind === "carte"}>
            <input
              class="carte-titre"
              aria-label="Titre de la carte"
              value={el().text}
              onPointerDown={(e) => e.stopPropagation()}
              onInput={(e) => setText(e.currentTarget.value)}
            />
          </Show>
          <button class="icon" title="Supprimer" onPointerDown={(e) => e.stopPropagation()} onClick={remove}>
            ×
          </button>
        </div>

        <Show
          when={el().kind !== "carte"}
          fallback={
            <Show
              when={!apercuDe(el())}
              fallback={
                <ApercuVue
                  sync={sync}
                  id={props.id}
                  onReglages={props.onReglages}
                  agrandie={props.agrandie}
                  onAgrandir={props.onAgrandir}
                  onPleinEcran={props.onPleinEcran}
                />
              }
            >
            <Show
              when={!estNavigateur(el())}
              fallback={
                <NavigateurVue
                  sync={sync}
                  agents={props.agents}
                  onReglages={props.onReglages}
                  agrandie={props.agrandie}
                  onAgrandir={props.onAgrandir}
                  onPleinEcran={props.onPleinEcran}
                />
              }
            >
            <CarteVue
              sync={sync}
              id={props.id}
              onCode={props.onCode}
              onReglages={props.onReglages}
              modeles={props.modeles}
              agrandie={props.agrandie}
              onAgrandir={props.onAgrandir}
              onPleinEcran={props.onPleinEcran}
              onEchap={props.onEchap}
            />
            </Show>
            </Show>
          }
        >
        <Show
          when={el().kind === "portal"}
          fallback={
            <textarea
              ref={textarea}
              value={el().text}
              placeholder="Écris une idée, une question, une hypothèse…"
              onInput={(e) => setText(e.currentTarget.value)}
            />
          }
        >
          <div class="portal-body">
            <input
              value={el().text}
              onInput={(e) => {
                const v = e.currentTarget.value;
                const t = el().target;
                sync.edit((d) => {
                  S.childText(d, "elements", props.id, "text").update(v);
                  if (t) S.renameCanvas(d, t, v);
                });
              }}
            />
            <span class="muted small mono">{inside()} élément(s)</span>
            <button onClick={() => el().target && props.onEnter(el().target!)}>Entrer →</button>
          </div>
        </Show>
        </Show>
        <Show when={!props.agrandie}>
          <div class="resize" onPointerDown={(e) => drag(e, "resize")} />
        </Show>
      </div>
    </Show>
  );
}

/** Les marques discrètes « observé par X » d'un élément ou du canevas, que
 * l'humain peut retirer (docs/notifier.md). */
function Observations(props: {
  sync: ProjectSync;
  cible: { element?: string; canvas?: string };
  agents: AgentNomme[];
  prefixe: string;
}) {
  const liste = () => observationsDe(props.sync.state.observations, props.cible);
  return (
    <Show when={liste().length > 0}>
      <div class={props.cible.element ? "observed-tags" : "observed-tags in-toolbar"}>
        <For each={liste()}>
          {([id, o]) => {
            const libelle = () => `${props.prefixe}${libelleObservation(o, props.agents)}`;
            return (
              <span class="observed-tag">
                {libelle()}
                <button
                  class="icon"
                  aria-label={`Retirer l'observation : ${libelle()}`}
                  title="Retirer l'observation"
                  onPointerDown={(e) => e.stopPropagation()}
                  onClick={() => props.sync.edit((d) => S.removeObservation(d, id), "observation retirée")}
                >
                  ×
                </button>
              </span>
            );
          }}
        </For>
      </div>
    </Show>
  );
}
