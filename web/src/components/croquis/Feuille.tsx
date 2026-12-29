// La feuille d'un croquis : elle se dessine à la souris, au stylet, au doigt et
// au clavier. Le geste se trace ici ; rien ne s'écrit avant sa fin.

import { For, type JSX, Show, createMemo, createSignal, createUniqueId, onCleanup, onMount } from "solid-js";

import {
  type Forme,
  HAUTEUR,
  LARGEUR,
  MAX_TEXTE,
  type Point,
  type Style,
  type Trait,
  boite,
  borner,
  corps,
  deplacer,
  direTrait,
  distance,
  encreDe,
  epaisseur,
  etirable,
  etirer,
  interligne,
  poser,
  replier,
  touche,
  tracer,
  viser,
} from "../../croquis";
import { type Taille, type Zoom, ZOOM_MAX, ZOOM_MIN, cran, echelleDe, recentrer } from "../../loupe";
import { Bouton, toucheZoom } from "../fichier/Outils";
import type { Croquis } from "./contexte";
import { OUTILS } from "./Outils";
import { courber, dessiner, simplifier } from "./trace";
import { tr } from "../../langues/langue";

const PAPIER: Taille = { w: LARGEUR, h: HAUTEUR };
const MARGE = 24;
/** Ce qui se touche autour du pointeur, en pixels. */
const RAYON = { souris: 6, doigt: 14 };
/** Un pas de flèche, sur la feuille. */
const PAS = 10;
const FLECHES: Record<string, [number, number]> = {
  ArrowLeft: [-PAS, 0],
  ArrowRight: [PAS, 0],
  ArrowUp: [0, -PAS],
  ArrowDown: [0, PAS],
};
/** La ligne de base, sous le haut d'une ligne de texte. */
export const base = (epais: boolean) => corps(epais) * 0.95;

interface Geste {
  id: number;
  stylet: boolean;
  bouger: (points: Point[], e: PointerEvent) => void;
  finir: () => void;
  annuler: () => void;
}
/** Un texte en cours d'écriture ; `id` : celui qu'il remplace. */
interface Saisie {
  id?: string;
  ou: Point;
  texte: string;
  style: Style;
}

function Dessin(props: { t: Forme & Style }): JSX.Element {
  const dessin = createMemo(() => (props.t.forme === "texte" ? null : dessiner(props.t)));
  const encre = () => encreDe(props.t.couleur);
  return (
    <Show
      when={dessin()}
      fallback={
        <Show when={props.t.forme === "texte" && props.t}>
          {(t) => (
            <text class="croquis-texte" font-size={String(corps(t().epais))} fill={encre()}>
              <For each={t().texte.split("\n")}>
                {(l, i) => (
                  <tspan x={t().x} y={t().y + i() * interligne(t().epais) + base(t().epais)}>
                    {l}
                  </tspan>
                )}
              </For>
            </text>
          )}
        </Show>
      }
    >
      {(d) => (
        <path d={d().d} fill={d().plein ? encre() : "none"} stroke={d().plein ? "none" : encre()} stroke-width={epaisseur(props.t.epais)} />
      )}
    </Show>
  );
}

export function Feuille(props: { c: Croquis; titre: string }) {
  const { c } = props;
  const [zoom, setZoom] = createSignal<Zoom>("page");
  const [cadre, setCadre] = createSignal<Taille>({ w: 0, h: 0 });
  const echelle = () => echelleDe(zoom(), PAPIER, { w: cadre().w - MARGE, h: cadre().h - MARGE });
  /** La forme qui se trace, ou celle qui bouge. */
  const [vif, setVif] = createSignal<(Forme & Style) | null>(null);
  const [bouge, setBouge] = createSignal<Trait | null>(null);
  const [gommes, setGommes] = createSignal<ReadonlySet<string>>(new Set());
  const [saisie, setSaisie] = createSignal<Saisie | null>(null);
  const touches = createUniqueId();
  let scene!: HTMLDivElement;
  let papier!: HTMLDivElement;
  let trait!: SVGPathElement;

  onMount(() => {
    const mesure = new ResizeObserver(([e]) => setCadre({ w: e.contentRect.width, h: e.contentRect.height }));
    mesure.observe(scene);
    // Sans quoi le navigateur suit aussi le doigt : après un trait vif, il
    // avalait l'appui suivant, sur un outil.
    const auDoigt = (e: TouchEvent) => !(e.target as Element).closest("textarea") && e.preventDefault();
    scene.addEventListener("touchstart", auDoigt, { passive: false });
    onCleanup(() => mesure.disconnect());
  });

  // ---- La vue --------------------------------------------------------------------

  /** Le canevas peut être zoomé : un pixel de l'écran n'est pas un pixel de la carte. */
  const surScene = (e: { clientX: number; clientY: number }) => {
    const r = scene.getBoundingClientRect();
    const k = r.width / scene.offsetWidth || 1;
    return { x: (e.clientX - r.left) / k, y: (e.clientY - r.top) / k };
  };
  const milieu = () => ({ x: scene.clientWidth / 2, y: scene.clientHeight / 2 });
  /** Change l'échelle en gardant au même endroit ce qui est au point visé. */
  const regler = (z: Zoom, vise = milieu()) => {
    const avant = echelle();
    const [x, y] = [scene.scrollLeft, scene.scrollTop];
    setZoom(z);
    const rapport = echelle() / avant;
    scene.scrollTo(recentrer(x, vise.x, rapport), recentrer(y, vise.y, rapport));
  };
  const parCran = (sens: 1 | -1) => regler(cran(echelle(), sens));

  /** Le point de la feuille sous le pointeur. */
  const pointDe = (e: PointerEvent, r = papier.getBoundingClientRect()): Point => {
    const [x, y] = borner([((e.clientX - r.left) / r.width) * LARGEUR, ((e.clientY - r.top) / r.height) * HAUTEUR]);
    return e.pointerType === "pen" ? [x, y, e.pressure] : [x, y];
  };
  const auCentre = (): Point => {
    const [r, s] = [papier.getBoundingClientRect(), scene.getBoundingClientRect()];
    const x = ((s.left + s.width / 2 - r.left) / r.width) * LARGEUR;
    return borner([Math.round(x), Math.round(((s.top + s.height / 2 - r.top) / r.height) * HAUTEUR)]);
  };
  const rayonDe = (e: PointerEvent) =>
    ((e.pointerType === "touch" ? RAYON.doigt : RAYON.souris) * LARGEUR) / papier.getBoundingClientRect().width;

  // ---- Les gestes ------------------------------------------------------------------

  const auStylo = (depart: Point) => {
    const brut = [depart];
    const style = c.style();
    const montrer = () => {
      const { d, plein } = dessiner({ forme: "stylo", points: courber(brut), ...style });
      trait.setAttribute("d", d);
      trait.style.fill = plein ? encreDe(style.couleur) : "none";
      trait.style.stroke = plein ? "none" : encreDe(style.couleur);
      trait.style.strokeWidth = String(epaisseur(style.epais));
    };
    const ranger = () => trait.setAttribute("d", "");
    montrer();
    return {
      bouger: (points: Point[]) => {
        brut.push(...points);
        montrer();
      },
      finir: () => {
        c.ajouter({ forme: "stylo", points: simplifier(courber(brut)) }, style);
        ranger();
      },
      annuler: ranger,
    };
  };

  const aLaGomme = (depart: Point, rayon: number) => {
    let ici = depart;
    const passer = (p: Point) => {
      const pris = c.traits().filter((t) => !gommes().has(t.id) && touche(t, ici, p, rayon, c.mesurer));
      if (pris.length > 0) setGommes((g) => new Set([...g, ...pris.map((t) => t.id)]));
      ici = p;
    };
    passer(depart);
    return {
      bouger: (points: Point[]) => points.forEach(passer),
      finir: () => {
        if (gommes().size > 0) c.effacer([...gommes()]);
        setGommes(new Set<string>());
      },
      annuler: () => setGommes(new Set<string>()),
    };
  };

  const aLaForme = (forme: "fleche" | "rectangle", depart: Point) => ({
    bouger: (points: Point[]) => {
      const f = tracer(forme, depart, points[points.length - 1]);
      setVif(f && { ...f, ...c.style() });
    },
    finir: () => {
      const f = vif();
      if (f) c.ajouter(f);
      setVif(null);
    },
    annuler: () => setVif(null),
  });

  const aLaMain = (depart: Point, rayon: number, e: PointerEvent) => {
    const deja = c.choisi();
    const coin = deja && coinDe(deja);
    const parCoin = !!coin && distance(depart, coin, coin) <= rayon * 1.5;
    const t = parCoin ? deja : viser(c.traits(), depart, rayon, c.mesurer);
    c.choisir(t?.id ?? null);
    let ici = { x: e.clientX, y: e.clientY };
    return {
      bouger: (points: Point[], e: PointerEvent) => {
        if (!t) {
          // Rien dessous : la feuille suit, si elle dépasse.
          const [a, b] = [surScene({ clientX: ici.x, clientY: ici.y }), surScene(e)];
          scene.scrollBy(a.x - b.x, a.y - b.y);
          ici = { x: e.clientX, y: e.clientY };
          return;
        }
        const p = points[points.length - 1];
        const [dx, dy] = [p[0] - depart[0], p[1] - depart[1]];
        // Un appui tremble : ce n'est pas encore un déplacement.
        if (!bouge() && Math.hypot(dx, dy) < rayon / 2) return;
        setBouge(parCoin ? etirer(t, dx, dy) : deplacer(t, dx, dy, c.mesurer));
      },
      finir: () => {
        const fait = bouge();
        if (fait) c.changer(fait, parCoin ? tr("forme étirée") : tr("forme déplacée"));
        setBouge(null);
      },
      annuler: () => setBouge(null),
    };
  };

  const auTexte = (depart: Point, rayon: number) => ({
    bouger: () => {},
    finir: () => {
      const la = c.traits().findLast((t) => t.forme === "texte" && touche(t, depart, depart, rayon, c.mesurer));
      if (la) modifier(la);
      else ecrire({ ou: [depart[0], Math.max(0, depart[1] - interligne(c.style().epais) / 2)], texte: "", style: c.style() });
    },
    annuler: () => {},
  });

  let geste: Geste | null = null;
  const doigts = new Map<number, { x: number; y: number }>();
  let pince: { ecart: number; echelle: number; x: number; y: number } | null = null;
  const deuxDoigts = () => {
    const [a, b] = [...doigts.values()];
    return { ecart: Math.hypot(a.x - b.x, a.y - b.y) || 1, x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
  };
  const abandonner = () => {
    geste?.annuler();
    geste = null;
  };

  const surAppui = (e: PointerEvent) => {
    if ((e.target as Element).closest("button, textarea")) return;
    if (e.pointerType === "touch") {
      // La paume, pendant que le stylet écrit.
      if (geste?.stylet) return;
      doigts.set(e.pointerId, surScene(e));
      if (doigts.size === 2) {
        abandonner();
        const d = deuxDoigts();
        pince = { ecart: d.ecart, echelle: echelle(), x: scene.scrollLeft + d.x, y: scene.scrollTop + d.y };
      }
      if (pince) return;
    } else if (e.pointerType === "pen") abandonner();
    if (e.button !== 0 || geste) return;
    // Après un appui du doigt, le navigateur reprendrait le focus au texte ouvert.
    e.preventDefault();
    // Écrivait : ce clic range le texte, et rien d'autre.
    const ecrivait = !!saisie();
    scene.focus({ preventScroll: true });
    if (ecrivait) return;
    scene.setPointerCapture(e.pointerId);
    const [p, rayon] = [pointDe(e), rayonDe(e)];
    const o = c.seule() ? "choisir" : c.outil();
    if (o !== "choisir") c.choisir(null);
    const suite =
      o === "stylo"
        ? auStylo(p)
        : o === "gomme"
          ? aLaGomme(p, rayon)
          : o === "choisir"
            ? aLaMain(p, rayon, e)
            : o === "texte"
              ? auTexte(p, rayon)
              : aLaForme(o, p);
    geste = { id: e.pointerId, stylet: e.pointerType === "pen", ...suite };
  };
  const surTrait = (e: PointerEvent) => {
    if (doigts.has(e.pointerId)) doigts.set(e.pointerId, surScene(e));
    if (pince && doigts.size >= 2) {
      const d = deuxDoigts();
      const z = Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, (pince.echelle * d.ecart) / pince.ecart));
      setZoom(z);
      const rapport = z / pince.echelle;
      scene.scrollTo(pince.x * rapport - d.x, pince.y * rapport - d.y);
      return;
    }
    if (geste?.id !== e.pointerId) return;
    // Tous les points de la main, pas seulement un par image.
    const l = e.getCoalescedEvents();
    const r = papier.getBoundingClientRect();
    geste.bouger((l.length > 0 ? l : [e]).map((x) => pointDe(x, r)), e);
  };
  const surLache = (e: PointerEvent, garder: boolean) => {
    doigts.delete(e.pointerId);
    // Le doigt qui reste ne se met pas à dessiner.
    if (doigts.size === 0) pince = null;
    if (geste?.id !== e.pointerId) return;
    const g = geste;
    geste = null;
    if (garder) g.finir();
    else g.annuler();
  };

  // ---- Écrire un texte ----------------------------------------------------------

  const ecrire = (s: Saisie) => {
    c.choisir(null);
    setSaisie(s);
  };
  const modifier = (t: Trait) => {
    if (t.forme === "texte") ecrire({ id: t.id, ou: [t.x, t.y], texte: t.texte, style: { couleur: t.couleur, epais: t.epais } });
  };
  /** Range ce qui s'écrivait ; vidé, un texte s'efface. */
  const rangerTexte = (garder: boolean) => {
    const s = saisie();
    if (!s) return;
    setSaisie(null);
    const avant = s.id && c.traits().find((t) => t.id === s.id);
    if (!garder || (s.id && !avant)) return;
    const texte = replier(s.texte.trim(), s.style.epais, LARGEUR - s.ou[0], c.mesurer);
    if (!avant) return void (texte && c.ajouter({ forme: "texte", x: s.ou[0], y: s.ou[1], texte }, s.style));
    if (!texte) c.effacer([avant.id]);
    else if (avant.forme === "texte" && avant.texte !== texte) c.changer({ ...avant, texte }, tr("texte modifié"));
  };

  // ---- Au clavier ------------------------------------------------------------------

  const suivante = (sens: 1 | -1) => {
    const l = c.traits();
    if (l.length === 0) return c.annoncer(tr("La feuille est vide."));
    const i = l.findIndex((t) => t.id === c.choisi()?.id);
    const t = l[i < 0 ? (sens > 0 ? 0 : l.length - 1) : (i + sens + l.length) % l.length];
    c.choisir(t.id);
    c.annoncer(direTrait(t));
  };
  const valider = () => {
    const t = c.choisi();
    const o = c.outil();
    if (t?.forme === "texte" && o !== "gomme") return modifier(t);
    if (o === "gomme") return t && c.effacer([t.id]);
    if (o === "choisir") return;
    if (o === "texte") return ecrire({ ou: auCentre(), texte: "", style: c.style() });
    const id = c.ajouter(poser(o, auCentre()));
    c.choisir(id);
    if (c.choisi()) c.annoncer(tr("Posé. {direTrait}", { direTrait: direTrait(c.choisi()!) }));
  };
  const surTouche = (e: KeyboardEvent) => {
    if (e.target !== scene || e.ctrlKey || e.metaKey || e.altKey) return;
    const t = c.choisi();
    const seule = c.seule();
    const fleche = FLECHES[e.key];
    const lettre = e.key.toLowerCase();
    const outil = OUTILS.find((o) => o.touche.toLowerCase() === lettre);
    let agir: (() => void) | undefined;
    if (lettre === "n") agir = () => suivante(e.shiftKey ? -1 : 1);
    else if (e.key === "Escape") agir = t ? () => c.choisir(null) : undefined;
    else if (seule) agir = undefined;
    else if (outil)
      agir = () => {
        c.setOutil(outil.id);
        c.annoncer(outil.nom);
      };
    else if (fleche && t)
      agir = () => {
        const fait = e.shiftKey ? etirer(t, ...fleche) : deplacer(t, ...fleche, c.mesurer);
        if (fait !== t) c.changer(fait, e.shiftKey ? tr("forme étirée") : tr("forme déplacée"), `croquis ${t.id}`);
      };
    else if ((e.key === "Delete" || e.key === "Backspace") && t) agir = () => c.effacer([t.id]);
    else if (e.key === "Enter") agir = valider;
    if (!agir) return void (toucheZoom(e, parCran, regler) && e.stopPropagation());
    e.preventDefault();
    e.stopPropagation();
    agir();
  };

  const montre = (t: Trait) => (bouge()?.id === t.id ? bouge()! : t);
  /** Où se tire la forme choisie. */
  const coinDe = (t: Trait): Point | null => {
    if (!etirable(t)) return null;
    if ("x2" in t) return [t.x2, t.y2];
    const b = boite(t);
    return [b.x + b.l, b.y + b.h];
  };
  const choisie = () => (saisie() || !c.choisi() ? null : montre(c.choisi()!));

  return (
    <div class="croquis-corps">
      <div
        ref={scene}
        class="croquis-scene"
        data-dessin=""
        data-outil={c.seule() ? "choisir" : c.outil()}
        role="application"
        aria-label={tr("Feuille du croquis {titre}", { titre: props.titre })}
        aria-describedby={touches}
        tabindex="0"
        on:keydown={surTouche}
        onPointerDown={surAppui}
        onPointerMove={surTrait}
        onPointerUp={(e) => surLache(e, true)}
        onPointerCancel={(e) => surLache(e, false)}
        onDblClick={(e) => {
          const t = c.choisi();
          if (t && !c.seule() && e.target !== e.currentTarget) modifier(t);
        }}
      >
        <div ref={papier} class="croquis-papier" style={{ width: `${LARGEUR * echelle()}px`, height: `${HAUTEUR * echelle()}px` }}>
          <Show when={c.fond()}>{(src) => <img src={src()} alt="" draggable={false} />}</Show>
          <svg viewBox={`0 0 ${LARGEUR} ${HAUTEUR}`} aria-hidden="true">
            <For each={c.traits()}>
              {(t) => (
                <Show when={!gommes().has(t.id) && saisie()?.id !== t.id}>
                  <Dessin t={montre(t)} />
                </Show>
              )}
            </For>
            <Show when={vif()}>{(t) => <Dessin t={t()} />}</Show>
            <path ref={trait} />
            <Show when={choisie()}>
              {(t) => {
                const b = () => boite(t(), c.mesurer);
                const marge = () => 6 + epaisseur(t().epais) / 2;
                return (
                  <>
                    <rect
                      class="croquis-choix"
                      x={b().x - marge()}
                      y={b().y - marge()}
                      width={b().l + 2 * marge()}
                      height={b().h + 2 * marge()}
                    />
                    <Show when={!c.seule() && coinDe(t())}>{(p) => <circle class="croquis-coin" cx={p()[0]} cy={p()[1]} r={5 / echelle()} />}</Show>
                  </>
                );
              }}
            </Show>
          </svg>
          <Show when={saisie()}>
            {(s) => {
              const lignes = () => s().texte.split("\n");
              const large = () => Math.max(...lignes().map((l) => c.mesurer(l, s().style.epais))) + corps(s().style.epais);
              return (
                <textarea
                  ref={(e) => queueMicrotask(() => (e.focus({ preventScroll: true }), e.select()))}
                  class="croquis-saisie"
                  aria-label={tr("Texte sur la feuille")}
                  title={tr("Entrée pour garder, Maj+Entrée pour une autre ligne")}
                  maxLength={MAX_TEXTE}
                  value={s().texte}
                  rows={lignes().length}
                  style={{
                    left: `${s().ou[0] * echelle()}px`,
                    top: `${s().ou[1] * echelle()}px`,
                    width: `${large() * echelle()}px`,
                    "font-size": `${corps(s().style.epais) * echelle()}px`,
                    color: encreDe(s().style.couleur),
                  }}
                  onInput={(e) => setSaisie({ ...s(), texte: e.currentTarget.value })}
                  onBlur={() => rangerTexte(true)}
                  on:keydown={(e: KeyboardEvent) => {
                    e.stopPropagation();
                    if (e.isComposing || (e.key !== "Escape" && (e.key !== "Enter" || e.shiftKey))) return;
                    e.preventDefault();
                    rangerTexte(e.key === "Enter");
                    scene.focus({ preventScroll: true });
                  }}
                />
              );
            }}
          </Show>
        </div>
      </div>
      <p class="croquis-touches small" id={touches}>
        <Show when={!c.seule()} fallback={<>{tr("N forme suivante")}</>}>{tr("N forme suivante, flèches déplacer, Maj+flèches étirer, Suppr effacer, Entrée poser ou écrire")}</Show>
      </p>
      <div class="croquis-pied">
        <Show when={!c.seule() && !saisie() && c.choisi()}>
          {(t) => (
            <span class="croquis-gestes" role="group" aria-label={tr("Forme choisie")}>
              <Show when={t().forme === "texte"}>
                <Bouton nom="crayon" libelle={tr("Modifier le texte")} onClick={() => modifier(t())} />
              </Show>
              <Bouton nom="supprimer" libelle={tr("Effacer la forme")} touche="Suppr" onClick={() => (c.effacer([t().id]), scene.focus({ preventScroll: true }))} />
            </span>
          )}
        </Show>
        <span class="croquis-gestes croquis-zoom" role="group" aria-label={tr("Zoom")}>
          <Bouton nom="moins" libelle={tr("Zoom arrière")} touche="-" onClick={() => parCran(-1)} />
          <button class="fichier-taux mono" aria-label={tr("Taille réelle")} title={tr("Taille réelle (1)")} onClick={() => regler(1)}>
            {Math.round(echelle() * 100)} %
          </button>
          <Bouton nom="plus" libelle={tr("Zoom avant")} touche="+" onClick={() => parCran(1)} />
          <Bouton nom="plein" libelle={tr("Voir en entier")} touche="0" actif={zoom() === "page"} onClick={() => regler("page")} />
        </span>
      </div>
    </div>
  );
}
