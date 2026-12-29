// Le dessin d'un flux (docs/flux.md § 3) : ses étapes et ses liens, sur un petit
// canevas à lui. `gestes` le rend modifiable ; `etats` le colore pendant qu'il
// tourne.

import { For, type JSX, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount, untrack } from "solid-js";

import { lireAppareil } from "../../appareil";
import { etroite } from "../../ecran";
import { type Flux, type Lien, type Noeud, type Probleme, SORTES, libelleSortie, resumeEtape, sorties } from "../../flux/modele";
import { type Etape, direEtape } from "../../flux/recits";
import { type Trajet, arrivee, boiteDe, cadre, chemin, milieu, montrerEtape, peutRelier, sortieDe, sous, tracer, trajet } from "../../flux/trace";
import { type Camera, type Point, creerGestes, toutVoir, zoomer } from "../../gestes";
import { creerMolette } from "../../molette";
import Icone from "../Icone";
import { tr } from "../../langues/langue";

export interface GestesDessin {
  deplacer: (id: string, p: Point) => void;
  relier: (de: string, sortie: string, vers: string) => void;
  delier: (lien: string) => void;
  supprimer: (id: string) => void;
  /** Un port cliqué, ou tiré dans le vide : de quoi choisir l'étape à y poser. */
  choisirSuite: (de: string, sortie: string, place?: Point) => void;
}

/** Ce que tire l'humain. */
type Prise =
  | { genre: "vue"; x: number; y: number; cam: Camera }
  | { genre: "etape"; id: string; dx: number; dy: number; x: number; y: number; bouge: boolean }
  | { genre: "lien"; de: string; sortie: string; x: number; y: number; bouge: boolean };

const ATTRAPE = 24;

export default function Dessin(props: {
  flux: Flux;
  choisi: string | null;
  onChoisir: (id: string | null) => void;
  titre: (element: string) => string;
  problemes?: Probleme[];
  etats?: Record<string, Etape>;
  gestes?: GestesDessin;
  children?: JSX.Element;
}) {
  let scene!: HTMLDivElement;
  const [cam, setCam] = createSignal<Camera>({ x: 0, y: 0, z: 1 });
  const [prise, setPrise] = createSignal<Prise | null>(null);
  /** Où est la main, dans le dessin. */
  const [main, setMain] = createSignal<Point>({ x: 0, y: 0 });
  /** L'étape tirée, tant que sa place n'est pas écrite. */
  const [tiree, setTiree] = createSignal<({ id: string } & Point) | null>(null);
  const [lienChoisi, setLienChoisi] = createSignal<string | null>(null);

  const noeuds = createMemo(() =>
    props.flux.noeuds.map((n) => {
      const t = tiree();
      return t?.id === n.id ? { ...n, x: t.x, y: t.y } : n;
    }),
  );
  const noeud = (id: string) => noeuds().find((n) => n.id === id);
  const ids = createMemo(() => props.flux.noeuds.map((n) => n.id), [], { equals: (a, b) => a.join() === b.join() });
  const liens = createMemo(() => props.flux.liens.map((l) => l.id), [], { equals: (a, b) => a.join() === b.join() });

  // ---- La vue ---------------------------------------------------------------

  /** La carte a pu être agrandie, et le canevas zoomé : l'échelle de l'écran. */
  const echelle = () => scene.getBoundingClientRect().width / scene.offsetWidth || 1;
  const enVue = (e: { clientX: number; clientY: number }): Point => {
    const r = scene.getBoundingClientRect();
    return { x: (e.clientX - r.left) / echelle(), y: (e.clientY - r.top) / echelle() };
  };
  const enDessin = (e: { clientX: number; clientY: number }): Point => {
    const [p, c] = [enVue(e), cam()];
    return { x: (p.x - c.x) / c.z, y: (p.y - c.y) / c.z };
  };
  let bougee = false;
  /** L'étape à garder sous les yeux : la choisie, sinon celle qui travaille. */
  const suivie = () => {
    const id = props.choisi ?? props.flux.noeuds.findLast((n) => ["en-cours", "pause", "humain"].includes(props.etats?.[n.id]?.etat ?? ""))?.id;
    return id ? noeud(id) : undefined;
  };
  const montrer = (c: Camera) => {
    const n = untrack(suivie);
    setCam(n ? montrerEtape(c, n, scene.clientWidth, scene.clientHeight) : c);
  };
  const cadrer = () => scene.clientWidth > 0 && montrer(cadre(untrack(noeuds), scene.clientWidth, scene.clientHeight));
  const toutMontrer = () => {
    bougee = true;
    setCam(toutVoir(noeuds().map(boiteDe), scene.clientWidth, scene.clientHeight));
  };
  const zoomerAuCentre = (f: number) => {
    bougee = true;
    setCam(zoomer(cam(), scene.clientWidth / 2, scene.clientHeight / 2, cam().z * f));
  };
  // Comme sur le canevas : deux doigts déplacent, pincer ou un cran zoome.
  const molette = creerMolette();
  const surMolette = (e: WheelEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const [g, c, k] = [molette(e, lireAppareil().molette, () => false), cam(), echelle()];
    bougee = true;
    if (g.sorte === "vue") setCam({ ...c, x: c.x - g.dx / k, y: c.y - g.dy / k });
    else if (g.sorte === "zoom") {
      const p = enVue(e);
      setCam(zoomer(c, p.x, p.y, c.z * g.facteur));
    }
  };
  // Une étape choisie, ou qui se met au travail, se montre en entier.
  createEffect(on(() => suivie()?.id, (id) => id && scene.clientWidth > 0 && montrer(cam()), { defer: true }));
  // Tant que la main n'a pas bougé la vue, elle se cadre seule, quelle que soit la place.
  const mesure = new ResizeObserver(() => (bougee ? scene.clientWidth > 0 && montrer(cam()) : cadrer()));
  onMount(() => {
    mesure.observe(scene);
    scene.addEventListener("wheel", surMolette, { passive: false });
  });
  onCleanup(() => mesure.disconnect());

  // ---- La main ----------------------------------------------------------------

  const doigts = creerGestes({
    camera: cam,
    poserCamera: (c) => ((bougee = true), setCam(c)),
    // L'appui long ne sert pas ici : une étape se tire aussitôt.
    saisir: () => ({ bouger() {}, finir() {} }),
  });
  /** Sur le canevas, le doigt déplace le canevas : la carte s'agrandit d'abord. */
  const auCanevas = (e: PointerEvent) => e.pointerType === "touch" && !!scene.closest(".viewport:not(.agrandi)");
  const tenir = (e: PointerEvent, p: Prise) => {
    if (e.button !== 0 || auCanevas(e)) return;
    e.stopPropagation();
    e.preventDefault();
    (document.activeElement as HTMLElement | null)?.blur();
    scene.focus({ preventScroll: true });
    scene.setPointerCapture(e.pointerId);
    setMain(enDessin(e));
    setPrise(p);
  };
  const surFond = (e: PointerEvent) => {
    if (auCanevas(e)) return;
    if (e.pointerType === "touch") {
      scene.setPointerCapture(e.pointerId);
      doigts.poser(e.pointerId, enVue(e), null, false);
      return;
    }
    tenir(e, { genre: "vue", ...enVue(e), cam: cam() });
  };
  const surEtape = (e: PointerEvent, id: string) => {
    const n = noeud(id)!;
    const p = enDessin(e);
    tenir(e, { genre: "etape", id, dx: p.x - n.x, dy: p.y - n.y, x: e.clientX, y: e.clientY, bouge: false });
  };
  const surPort = (e: PointerEvent, de: string, sortie: string) => tenir(e, { genre: "lien", de, sortie, x: e.clientX, y: e.clientY, bouge: false });
  const bouger = (e: PointerEvent) => {
    if (e.pointerType === "touch" && !prise()) return doigts.bouger(e.pointerId, enVue(e));
    const t = prise();
    if (!t) return;
    e.stopPropagation();
    if (t.genre === "vue") {
      const p = enVue(e);
      bougee = true;
      setCam({ ...t.cam, x: t.cam.x + p.x - t.x, y: t.cam.y + p.y - t.y });
      return;
    }
    // Une main qui tremble en cliquant ne tire rien ; un flux suivi ne se dessine pas.
    if (!props.gestes) return;
    if (!t.bouge && Math.hypot(e.clientX - t.x, e.clientY - t.y) < 4) return;
    t.bouge = true;
    bougee = true;
    const p = enDessin(e);
    setMain(p);
    if (t.genre === "etape") setTiree({ id: t.id, x: p.x - t.dx, y: p.y - t.dy });
  };
  const lacher = (e: PointerEvent) => {
    if (e.pointerType === "touch" && !prise()) {
      doigts.lever(e.pointerId);
      if (!doigts.aBouge() && e.type === "pointerup") choisir(null);
      return;
    }
    const t = prise();
    // Avant de lâcher le lien : ensuite, il n'a plus de cible.
    const vers = cible();
    setPrise(null);
    if (!t) return;
    if (t.genre === "vue") {
      const p = enVue(e);
      if (Math.hypot(p.x - t.x, p.y - t.y) < 4) choisir(null);
    } else if (t.genre === "etape") {
      const place = tiree();
      if (place && e.type === "pointerup") props.gestes!.deplacer(t.id, place);
      setTiree(null);
      if (!t.bouge) choisir(t.id);
    } else if (e.type === "pointerup") {
      const de = noeud(t.de);
      if (!de) return;
      if (!t.bouge) props.gestes!.choisirSuite(t.de, t.sortie);
      else if (vers) props.gestes!.relier(t.de, t.sortie, vers.id);
      // Relâché dans le vide, loin de l'étape : une étape neuve s'y pose.
      else if (!sous(noeuds(), main(), ATTRAPE)) props.gestes!.choisirSuite(t.de, t.sortie, { x: main().x, y: main().y - boiteDe(de).h / 2 });
    }
  };
  const choisir = (id: string | null) => {
    setLienChoisi(null);
    props.onChoisir(id);
  };
  /** Le lien tiré, et l'étape où il arriverait. */
  const lienTire = () => {
    const t = prise();
    return t?.genre === "lien" ? t : null;
  };
  const cible = (): Noeud | null => {
    const t = lienTire();
    const de = t && noeud(t.de);
    if (!de) return null;
    const vers = sous(noeuds(), main(), ATTRAPE);
    return vers && peutRelier(de, vers) ? vers : null;
  };

  const surTouche = (e: KeyboardEvent) => {
    if (e.key !== "Delete" && e.key !== "Backspace") return;
    if (!props.gestes) return;
    const l = lienChoisi();
    e.preventDefault();
    if (l) {
      setLienChoisi(null);
      props.gestes.delier(l);
    } else if (props.choisi) props.gestes.supprimer(props.choisi);
    scene.focus({ preventScroll: true });
  };

  const traceDe = (l: Lien): Trajet | null => {
    const [de, vers] = [noeud(l.de), noeud(l.vers)];
    return de && vers ? trajet(noeuds(), de, l.sortie, vers) : null;
  };
  /** Un lien par où le flux est passé. */
  const pris = (l: Lien) => {
    const [de, vers] = [props.etats?.[l.de], props.etats?.[l.vers]];
    return !!de && !!vers && de.passages.some((p) => p.branche === l.sortie);
  };

  return (
    <div
      ref={scene}
      class="flux-scene"
      classList={{ tirant: !!prise() }}
      tabindex="-1"
      role="group"
      aria-label={tr("Dessin du flux")}
      style={{ "background-position": `${cam().x}px ${cam().y}px` }}
      onPointerDown={surFond}
      onPointerMove={bouger}
      onPointerUp={lacher}
      onPointerCancel={lacher}
      onKeyDown={surTouche}
    >
      <div class="flux-monde" style={{ transform: `translate(${cam().x}px, ${cam().y}px) scale(${cam().z})` }}>
        <svg class="flux-liens" aria-hidden="true">
          <For each={liens()}>
            {(id) => {
              const l = () => props.flux.liens.find((x) => x.id === id);
              const t = () => {
                const x = l();
                return x ? traceDe(x) : null;
              };
              return (
                <Show when={t()}>
                  {(t) => (
                    <g classList={{ choisi: lienChoisi() === id, pris: pris(l()!), echec: l()!.sortie === "erreur" }} data-lien={id} data-de={l()!.de}>
                      <path class="flux-lien" d={chemin(t())} />
                      <Show when={props.gestes}>
                        <path
                          class="flux-lien-prise"
                          d={chemin(t())}
                          onPointerDown={(e) => {
                            if (auCanevas(e)) return;
                            e.stopPropagation();
                            e.preventDefault();
                            scene.focus({ preventScroll: true });
                            props.onChoisir(null);
                            setLienChoisi(id);
                          }}
                        />
                      </Show>
                    </g>
                  )}
                </Show>
              );
            }}
          </For>
          <Show when={lienTire()}>
            {(t) => <path class="flux-lien tire" d={chemin(tracer(sortieDe(noeud(t().de)!, t().sortie), cible() ? arrivee(cible()!) : main()))} />}
          </Show>
        </svg>

        <For each={ids()}>
          {(id) => {
            const n = createMemo<Noeud>((avant) => noeud(id) ?? avant!);
            const etat = () => props.etats?.[id];
            const siens = () => (props.problemes ?? []).filter((p) => p.noeud === id);
            const grave = () => siens().some((p) => p.grave);
            return (
              <div
                class="flux-etape"
                classList={{
                  choisie: props.choisi === id,
                  cible: cible()?.id === id,
                  grave: grave(),
                  [etat()?.etat ?? "jamais"]: !!props.etats,
                }}
                data-etape={id}
                data-etat={etat()?.etat}
                style={{ transform: `translate(${n().x}px, ${n().y}px)` }}
              >
                <button
                  class="flux-etape-corps"
                  aria-label={[n().nom || tr("Sans nom"), SORTES[n().sorte].nom, etat() ? direEtape(etat()!) : "", siens()[0]?.texte ?? ""].filter(Boolean).join(", ")}
                  aria-pressed={props.choisi === id ? "true" : "false"}
                  onPointerDown={(e) => surEtape(e, id)}
                  // La souris choisit en relâchant ; ici, le clavier.
                  onClick={(e) => e.detail === 0 && choisir(id)}
                >
                  <span class="flux-etape-icone">
                    <Icone nom={SORTES[n().sorte].icone} taille={18} />
                  </span>
                  <span class="flux-etape-texte">
                    <strong>{n().nom || tr("Sans nom")}</strong>
                    <span class="muted small">{resumeEtape(n(), props.titre, props.flux.nom) || tr("À régler")}</span>
                  </span>
                  <Show when={etat()}>{(e) => <span class="flux-etape-etat small">{direEtape(e())}</span>}</Show>
                </button>
                <Show when={siens().length > 0}>
                  <span class="flux-etape-avis" classList={{ grave: grave() }} title={siens().map((p) => p.texte).join("\n")}>
                    !
                  </span>
                </Show>
                <Show when={n().sorte !== "depart"}>
                  <span class="flux-port entree" aria-hidden="true" />
                </Show>
                <For each={sorties(n().sorte)}>
                  {(s) => {
                    const y = () => sortieDe({ ...n(), x: 0, y: 0 }, s).y;
                    const relie = () => props.flux.liens.some((l) => l.de === id && l.sortie === s);
                    return (
                      <Show
                        when={props.gestes}
                        fallback={<span class="flux-port" classList={{ echec: s === "erreur" }} style={{ top: `${y()}px` }} aria-hidden="true" />}
                      >
                        <button
                          class="flux-port sortie"
                          classList={{ relie: relie(), echec: s === "erreur" }}
                          style={{ top: `${y()}px` }}
                          data-sortie={s}
                          title={tr("{libelleSortie} : tire vers une étape, ou clique pour en ajouter une", { libelleSortie: libelleSortie(s) })}
                          aria-label={tr("{libelleSortie}, après {nom}", { libelleSortie: libelleSortie(s), nom: n().nom })}
                          onPointerDown={(e) => surPort(e, id, s)}
                          onClick={(e) => e.detail === 0 && props.gestes!.choisirSuite(id, s)}
                        >
                          <Show when={!relie()}>
                            <Icone nom="plus" taille={12} />
                          </Show>
                        </button>
                      </Show>
                    );
                  }}
                </For>
                <Show when={sorties(n().sorte).length > 1}>
                  <For each={sorties(n().sorte).filter((s) => s !== "sortie")}>
                    {(s) => (
                      <span class="flux-port-nom" classList={{ echec: s === "erreur" }} style={{ top: `${sortieDe({ ...n(), x: 0, y: 0 }, s).y}px` }}>
                        {libelleSortie(s)}
                      </span>
                    )}
                  </For>
                </Show>
              </div>
            );
          }}
        </For>

        <Show when={props.gestes && props.flux.liens.find((l) => l.id === lienChoisi())}>
          {(l) => {
            const m = () => {
              const t = traceDe(l());
              return t ? milieu(t) : { x: 0, y: 0 };
            };
            return (
              <button
                class="flux-couper icon"
                style={{ transform: `translate(${m().x}px, ${m().y}px)` }}
                aria-label={tr("Retirer ce lien")}
                title={tr("Retirer ce lien")}
                onPointerDown={(e) => e.stopPropagation()}
                onClick={() => {
                  const id = l().id;
                  setLienChoisi(null);
                  props.gestes!.delier(id);
                }}
              >
                <Icone nom="fermer" taille={14} />
              </button>
            );
          }}
        </Show>
      </div>
      <div class="flux-zoom" role="group" aria-label={tr("Zoom du dessin")} onPointerDown={(e) => e.stopPropagation()}>
        <Show when={!etroite()}>
          <button class="icon" aria-label={tr("Dézoomer le dessin")} title={tr("Dézoomer")} onClick={() => zoomerAuCentre(1 / 1.25)}>
            <Icone nom="moins" taille={16} />
          </button>
          <button class="icon" aria-label={tr("Zoomer le dessin")} title={tr("Zoomer")} onClick={() => zoomerAuCentre(1.25)}>
            <Icone nom="plus" taille={16} />
          </button>
        </Show>
        <button class="icon" aria-label={tr("Voir tout le flux")} title={tr("Voir tout")} onClick={toutMontrer}>
          <Icone nom="agrandir" taille={16} />
        </button>
      </div>
      {props.children}
    </div>
  );
}
