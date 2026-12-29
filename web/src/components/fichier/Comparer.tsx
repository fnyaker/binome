// Une version comparée au disque (docs/fichier.md § 2), pour une image ou une
// page de PDF : côte à côte, l'une sur l'autre avec un curseur, ou les écarts.

import { For, Match, Show, Switch, createEffect, createMemo, createResource, createSignal, on, onCleanup, onMount } from "solid-js";

import { ecarts, partDite } from "../../comparaison";
import type { Source } from "../../fichier";
import { type Taille, type Zoom, cran, echelleDe } from "../../loupe";
import { Attente } from "./Image";
import type { ContexteFichier } from "./contexte";
import { BarreOutils, Bouton, CommandesZoom, Segments, toucheZoom } from "./Outils";
import { chargerPdfjs, ouvrirPdf } from "./pdfjs";
import { tr } from "../../langues/langue";

/** Un côté de la comparaison : ses pages (une image en a une). */
interface Cote {
  pages: number;
  dessiner: (page: number, max: number) => Promise<HTMLCanvasElement>;
  fermer: () => void;
}

/** Le plus long côté comparé, en pixels. */
const NET = 2000;
/** Assez pour voir qu'une page a changé. */
const SURVOL = 1000;

const toile = (w: number, h: number) =>
  Object.assign(document.createElement("canvas"), { width: Math.max(1, Math.round(w)), height: Math.max(1, Math.round(h)) });

async function ouvrirImage(f: ContexteFichier, source: Source | null): Promise<Cote> {
  const url = URL.createObjectURL(await f.api.octets(f.chemin, source));
  const i = new Image();
  i.src = url;
  try {
    await i.decode();
  } catch {
    URL.revokeObjectURL(url);
    throw new Error(tr("Cette image ne se lit pas."));
  }
  const [w, h] = i.naturalWidth && i.naturalHeight ? [i.naturalWidth, i.naturalHeight] : [300, 150];
  return {
    pages: 1,
    fermer: () => URL.revokeObjectURL(url),
    dessiner: async (_page, max) => {
      const k = Math.min(1, max / Math.max(w, h));
      const t = toile(w * k, h * k);
      t.getContext("2d")!.drawImage(i, 0, 0, t.width, t.height);
      return t;
    },
  };
}

async function ouvrirPages(f: ContexteFichier, source: Source | null, empreinte: string): Promise<Cote> {
  const { pdfjs } = await chargerPdfjs();
  const tache = ouvrirPdf(pdfjs, f.api.adresse(f.chemin, source, empreinte));
  // Personne ici pour donner un mot de passe.
  tache.onPassword = () => void tache.destroy();
  const doc = await tache.promise.catch(() => {
    throw new Error(tr("Ce PDF ne se lit pas, ou demande un mot de passe."));
  });
  return {
    pages: doc.numPages,
    fermer: () => void tache.destroy(),
    dessiner: async (n, max) => {
      const p = await doc.getPage(n);
      const { width, height } = p.getViewport({ scale: 1 });
      const viewport = p.getViewport({ scale: Math.min(2, max / Math.max(width, height)) });
      const canvas = toile(viewport.width, viewport.height);
      await p.render({ canvas, viewport }).promise;
      return canvas;
    },
  };
}

const pixels = (t: HTMLCanvasElement) => t.getContext("2d")!.getImageData(0, 0, t.width, t.height);
const VIDE = { width: 0, height: 0, data: new Uint8ClampedArray() };
const comparer = (a: HTMLCanvasElement | null, b: HTMLCanvasElement | null, couleur: [number, number, number]) =>
  ecarts(a ? pixels(a) : VIDE, b ? pixels(b) : VIDE, couleur);

type Mode = "cote" | "curseur" | "ecarts";
const MODES: { id: Mode; libelle: string; titre: string }[] = [
  { id: "cote", libelle: tr("Côte à côte"), titre: tr("Les deux, l'une à côté de l'autre") },
  { id: "curseur", libelle: tr("Curseur"), titre: tr("L'une sur l'autre : le curseur découvre l'ancienne") },
  { id: "ecarts", libelle: tr("Écarts"), titre: tr("Ce qui a changé, en couleur") },
];

export default function Comparer(props: {
  f: ContexteFichier;
  empreinteDisque: string;
  /** Le nom de l'ancienne. */
  ancienne?: string;
}) {
  const { f } = props;
  const CETTE = props.ancienne ?? tr("Cette version");
  const ouvrir = (source: Source | null, empreinte: string) =>
    f.infos().vue === "pdf" ? ouvrirPages(f, source, empreinte) : ouvrirImage(f, source);
  const fermer = (c: Promise<Cote>) => void c.then((x) => x.fermer(), () => {});
  const ouverts = new Set<Promise<Cote>>();
  const cote = (source: Source | null, empreinte: () => string) =>
    createResource(empreinte, (e) => {
      const c = ouvrir(source, e);
      ouverts.add(c);
      return c;
    });
  onCleanup(() => ouverts.forEach(fermer));
  const [avant, rouvrirAvant] = cote(f.source(), () => f.infos().empreinte);
  const [apres, rouvrirApres] = cote(null, () => props.empreinteDisque);
  const reessayer = () => {
    void rouvrirAvant.refetch();
    void rouvrirApres.refetch();
  };
  const erreur = () => (avant.error ?? apres.error ?? page_.error) as Error | undefined;

  const pages = () => (avant.error || apres.error ? 0 : Math.max(avant.latest?.pages ?? 0, apres.latest?.pages ?? 0));
  const [page, setPage] = createSignal(f.gardee().page ?? 1);
  const dessin = (c: Cote, n: number, max: number) => (n <= c.pages ? c.dessiner(n, max) : null);
  const [page_] = createResource(
    () => !avant.error && !apres.error && avant() && apres() && { a: avant()!, b: apres()!, n: Math.min(page(), pages()) },
    async ({ a, b, n }) => {
      const [x, y] = await Promise.all([dessin(a, n, NET), dessin(b, n, NET)]);
      return { avant: x, apres: y, n };
    },
  );
  const paire = () => (page_.error ? undefined : page_.latest);
  const taille = (): Taille => ({
    w: Math.max(paire()?.avant?.width ?? 1, paire()?.apres?.width ?? 1),
    h: Math.max(paire()?.avant?.height ?? 1, paire()?.apres?.height ?? 1),
  });

  // ---- La page suivante qui a changé ------------------------------------------------

  const [cherche, setCherche] = createSignal(false);
  let fini = false;
  onCleanup(() => (fini = true));
  const prochaine = async () => {
    const [a, b, total, depart] = [avant()!, apres()!, pages(), page()];
    setCherche(true);
    try {
      for (let i = 1; i < total && !fini; i++) {
        const n = ((depart - 1 + i) % total) + 1;
        const [x, y] = await Promise.all([dessin(a, n, SURVOL), dessin(b, n, SURVOL)]);
        if (comparer(x, y, [0, 0, 0]).part === 0) continue;
        setCherche(false);
        return setPage(n);
      }
      f.dire(tr("Aucune autre page n'a changé."));
    } catch (e) {
      f.echouer(e);
    }
    setCherche(false);
  };

  // ---- Montrer ------------------------------------------------------------------------

  const [mode, setMode] = createSignal<Mode>("cote");
  const [zoom, setZoom] = createSignal<Zoom>("page");
  const [cadre, setCadre] = createSignal<Taille>({ w: 0, h: 0 });
  const [coupe, setCoupe] = createSignal(50);
  let hote!: HTMLDivElement;
  let encre!: HTMLSpanElement;
  onMount(() => {
    const mesure = new ResizeObserver(([e]) => setCadre({ w: e.contentRect.width, h: e.contentRect.height }));
    mesure.observe(hote);
    onCleanup(() => mesure.disconnect());
  });
  const MARGE = 24;
  const enColonnes = () => mode() === "cote" && !f.etroit();
  const enRangs = () => mode() === "cote" && f.etroit();
  const LEGENDE = 28;
  const echelle = () =>
    echelleDe(zoom(), taille(), {
      w: cadre().w / (enColonnes() ? 2 : 1) - MARGE,
      h: (cadre().h - (enRangs() ? 2 : 1) * LEGENDE) / (enRangs() ? 2 : 1) - MARGE,
    });
  const parCran = (sens: 1 | -1) => setZoom(cran(echelle(), sens));
  const mesures = (t: Taille) => ({ width: `${t.w * echelle()}px`, height: `${t.h * echelle()}px` });
  const differences = createMemo(() => {
    const p = paire();
    if (mode() !== "ecarts" || !p) return null;
    const c = getComputedStyle(encre).color.match(/[\d.]+/g)!.map(Number);
    const e = comparer(p.avant, p.apres, [c[0], c[1], c[2]]);
    const t = toile(e.width, e.height);
    t.getContext("2d")!.putImageData(new ImageData(new Uint8ClampedArray(e.data), e.width, e.height), 0, 0);
    return { toile: t, part: e.part };
  });
  /** Les deux côtés défilent ensemble. */
  const suivre = (e: Event) => {
    const de = e.currentTarget as HTMLElement;
    for (const s of hote.querySelectorAll<HTMLElement>(".fichier-scene"))
      if (s !== de) s.scrollTo(de.scrollLeft, de.scrollTop);
  };
  const Dessin = (p: { t: HTMLCanvasElement | null; nom: string }) => {
    const etiquette = () => p.nom;
    return (
      <Show when={p.t} fallback={<p class="fichier-sans-page">{tr("Cette page n'y est pas.")}</p>} keyed>
        {(t) => {
          t.setAttribute("role", "img");
          createEffect(() => t.setAttribute("aria-label", etiquette()));
          return <div class="fichier-papier" style={mesures({ w: t.width, h: t.height })}>{t}</div>;
        }}
      </Show>
    );
  };
  const cotes = () => [
    { titre: CETTE, t: paire()!.avant },
    { titre: tr("À présent"), t: paire()!.apres },
  ];
  const surTouche = (e: KeyboardEvent) => void toucheZoom(e, parCran, setZoom);
  createEffect(on(page, (n) => f.infos().vue === "pdf" && f.garder({ page: n }), { defer: true }));

  return (
    <>
      <BarreOutils f={f}>
        <Segments libelle={tr("Façon de comparer")} valeur={mode()} options={MODES} onChange={setMode} />
        <Show when={pages() > 1}>
          <span class="fichier-pages" role="group" aria-label={tr("Pages")}>
            <span class="fichier-retourne">
              <Bouton nom="chevron" libelle={tr("Page précédente")} disabled={page() <= 1} onClick={() => setPage(page() - 1)} />
            </span>
            <span class="muted mono">
              {Math.min(page(), pages())} / {pages()}
            </span>
            <Bouton nom="chevron" libelle={tr("Page suivante")} disabled={page() >= pages()} onClick={() => setPage(page() + 1)} />
          </span>
          <button class="court" disabled={cherche()} title={tr("Aller à la page suivante qui a changé")} onClick={() => void prochaine()}>
            {cherche() ? tr("Recherche…") : tr("Page changée")}
          </button>
        </Show>
        <CommandesZoom echelle={echelle()} zoom={zoom()} onCran={parCran} onZoom={setZoom} />
      </BarreOutils>
      <div ref={hote} class="fichier-comparer" classList={{ rangs: enRangs() }}>
        <span ref={encre} class="fichier-encre-ecart" hidden />
        <Show when={!erreur() && paire()} fallback={<Attente erreur={erreur()?.message ?? null} onReessayer={reessayer} />}>
          <Switch>
            <Match when={mode() === "cote"}>
              <For each={[0, 1]}>
                {(i) => (
                  <figure>
                    <figcaption>{cotes()[i].titre}</figcaption>
                    <div class="fichier-scene fichier-image" tabindex="0" role="region" aria-label={cotes()[i].titre} onScroll={suivre} on:keydown={surTouche}>
                      <Dessin t={cotes()[i].t} nom={cotes()[i].titre} />
                    </div>
                  </figure>
                )}
              </For>
            </Match>
            <Match when={mode() === "curseur"}>
              <figure>
                <figcaption>
                  <span>{CETTE}</span>
                  <span>{tr("À présent")}</span>
                </figcaption>
                <div class="fichier-scene fichier-image" on:keydown={surTouche}>
                  <div class="fichier-pile" style={{ ...mesures(taille()), "--coupe": `${coupe()}%` }}>
                    <Dessin t={paire()!.apres} nom={tr("À présent")} />
                    <div class="fichier-dessus">
                      <Dessin t={paire()!.avant} nom={CETTE} />
                    </div>
                    <span class="fichier-lame" />
                    <input
                      type="range"
                      min="0"
                      max="100"
                      step="0.5"
                      aria-label={tr("Part montrée de l'ancienne version")}
                      value={coupe()}
                      onInput={(e) => setCoupe(Number(e.currentTarget.value))}
                    />
                  </div>
                </div>
              </figure>
            </Match>
            <Match when={differences()}>
              {(d) => (
                <figure>
                  <figcaption role="status">{partDite(d().part)}</figcaption>
                  <div class="fichier-scene fichier-image" tabindex="0" role="region" aria-label={tr("Écarts")} on:keydown={surTouche}>
                    <Dessin t={d().toile} nom={tr("Ce qui a changé, en couleur")} />
                  </div>
                </figure>
              )}
            </Match>
          </Switch>
        </Show>
      </div>
    </>
  );
}
