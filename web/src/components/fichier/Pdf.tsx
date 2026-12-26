// Un PDF (docs/fichier.md § 1) : ses pages en défilement continu, son texte à
// sélectionner, le zoom et la recherche. Réécrit, il se recharge à la même page.

import type { PDFDocumentLoadingTask } from "pdfjs-dist";
import type { EventBus, PDFFindController, PDFLinkService, PDFViewer } from "pdfjs-dist/web/pdf_viewer.mjs";
import { Show, createEffect, createSignal, on, onCleanup, onMount } from "solid-js";

import { nomDe } from "../../code";
import { type Zoom, cran } from "../../loupe";
import Icone from "../Icone";
import { type ContexteFichier, creerPlace } from "./contexte";
import { Attente } from "./Image";
import { BarreOutils, Bouton, CommandesZoom, Rien, Telecharger, toucheZoom } from "./Outils";
import { chargerPdfjs, ouvrirPdf } from "./pdfjs";

interface Place {
  pageNumber: number;
  left: number;
  top: number;
}

const enPdfjs = (z: Zoom | undefined) => (z === "page" ? "page-fit" : typeof z === "number" ? String(z) : "page-width");

export default function VuePdf(props: { f: ContexteFichier }) {
  const { f } = props;
  const depart = f.gardee();
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [abime, setAbime] = createSignal(false);
  const [secret, setSecret] = createSignal<{ refuse: boolean; donner: (mot: string) => void } | null>(null);
  const [pages, setPages] = createSignal(0);
  const [page, setPage] = createSignal(1);
  const [echelle, setEchelle] = createSignal(1);
  const [zoom, setZoom] = createSignal<Zoom>(depart.zoom ?? "largeur");
  let scene!: HTMLDivElement;
  let vue: PDFViewer | undefined;
  let bus: EventBus | undefined;
  let liens: PDFLinkService | undefined;
  let tache: PDFDocumentLoadingTask | undefined;
  let tour = 0;
  const retenir = creerPlace(f);
  let place: Place | null = depart.page ? { pageNumber: depart.page, left: depart.x ?? 0, top: depart.y ?? 0 } : null;
  /** Les pages se posent : ce qui défile alors n'est pas un geste. */
  let pose = true;

  // ---- Ouvrir, et rouvrir au même endroit ------------------------------------------

  const allerA = (p: Place) =>
    vue!.scrollPageIntoView({
      pageNumber: Math.min(p.pageNumber, vue!.pagesCount),
      // Le haut de la vue, dans la page : sans lui, le haut de la page.
      destArray: p.top ? [null, { name: "XYZ" }, p.left, p.top, null] : undefined,
      allowNegativeOffset: true,
    });
  const ouvrir = async () => {
    const n = ++tour;
    setErreur(null);
    setAbime(false);
    let nouvelle: PDFDocumentLoadingTask | undefined;
    try {
      const { pdfjs, vues } = await chargerPdfjs();
      if (n !== tour) return;
      nouvelle = ouvrirPdf(pdfjs, f.api.adresse(f.chemin, f.source(), f.infos().empreinte));
      nouvelle.onPassword = (donner: (mot: string) => void, raison: number) =>
        n === tour && setSecret({ refuse: raison === pdfjs.PasswordResponses.INCORRECT_PASSWORD, donner });
      const doc = await nouvelle.promise;
      if (n !== tour) return void nouvelle.destroy();
      setSecret(null);
      const lecteur = vue ?? monter(pdfjs, vues);
      pose = true;
      lecteur.setDocument(doc);
      liens!.setDocument(doc);
      // L'ancien ne part qu'une fois le nouveau là.
      void tache?.destroy();
      tache = nouvelle;
      setPages(doc.numPages);
    } catch (e) {
      if (n !== tour) return;
      void nouvelle?.destroy();
      const nom = (e as Error).name;
      // Un PDF à moitié écrit : l'ancien reste à l'écran jusqu'au prochain changement.
      if (nom === "InvalidPDFException") {
        if (tache) f.dire("Ce PDF est en train de changer : tu vois encore le précédent.");
        else setAbime(true);
      } else setErreur((e as Error).message);
    }
  };
  const monter = (pdfjs: typeof import("pdfjs-dist"), vues: typeof import("pdfjs-dist/web/pdf_viewer.mjs")) => {
    bus = new vues.EventBus();
    liens = new vues.PDFLinkService({ eventBus: bus, externalLinkTarget: vues.LinkTarget.BLANK, externalLinkRel: "noopener noreferrer" });
    const findController: PDFFindController = new vues.PDFFindController({ eventBus: bus, linkService: liens });
    vue = new vues.PDFViewer({
      container: scene,
      eventBus: bus,
      linkService: liens,
      findController,
      annotationMode: pdfjs.AnnotationMode.ENABLE,
      annotationEditorMode: pdfjs.AnnotationEditorType.DISABLE,
      removePageBorders: true,
    });
    liens.setViewer(vue);
    bus.on("pagesinit", () => {
      vue!.currentScaleValue = enPdfjs(zoom());
      if (place) allerA(place);
      pose = false;
      viser();
      if (cherche() && q()) chercher("");
    });
    bus.on("pagechanging", (e: { pageNumber: number }) => setPage(e.pageNumber));
    bus.on("scalechanging", (e: { scale: number }) => setEchelle(e.scale));
    bus.on("updateviewarea", ({ location: l }: { location: Place }) => {
      if (pose || !scene.offsetWidth) return;
      place = { pageNumber: l.pageNumber, left: l.left, top: l.top };
      retenir({ page: l.pageNumber, x: l.left, y: l.top });
    });
    bus.on("updatefindmatchescount", (e: { matchesCount: Trouve }) => setTrouve(e.matchesCount));
    bus.on("updatefindcontrolstate", (e: { matchesCount: Trouve; state: number }) => {
      setTrouve(e.matchesCount);
      // 3 : il cherche encore.
      setEnCours(e.state === 3);
    });
    return vue;
  };
  createEffect(on(() => f.infos().empreinte, () => void ouvrir()));
  onMount(() => {
    let largeur = 0;
    const mesure = new ResizeObserver(() => {
      if (!vue || !scene.clientWidth || scene.clientWidth === largeur) return;
      largeur = scene.clientWidth;
      if (typeof zoom() !== "number") vue.currentScaleValue = enPdfjs(zoom());
      vue.update();
    });
    mesure.observe(scene);
    onCleanup(() => mesure.disconnect());
  });
  onCleanup(() => {
    tour = -1;
    vue?.setDocument(null as never);
    liens?.setDocument(null as never);
    void tache?.destroy();
  });

  // ---- Page et zoom ------------------------------------------------------------------

  const allerPage = (n: number) => {
    if (vue && n >= 1 && n <= pages()) vue.currentPageNumber = n;
  };
  /** La page qu'un agent, une autre carte ou un lien demande. */
  const viser = () => {
    const n = f.endroit()?.endroit.page;
    if (n) allerPage(Math.min(n, pages()));
  };
  createEffect(on(() => f.endroit()?.n, () => pages() > 0 && viser(), { defer: true }));
  const regler = (z: Zoom) => {
    if (!vue) return;
    setZoom(z);
    vue.currentScaleValue = enPdfjs(z);
    f.garder({ zoom: z });
  };
  const parCran = (sens: 1 | -1) => regler(cran(echelle(), sens));

  // ---- Chercher ----------------------------------------------------------------------

  interface Trouve {
    current: number;
    total: number;
  }
  const [cherche, setCherche] = createSignal(false);
  const [q, setQ] = createSignal("");
  const [trouve, setTrouve] = createSignal<Trouve>({ current: 0, total: 0 });
  const [enCours, setEnCours] = createSignal(false);
  let champ: HTMLInputElement | undefined;
  const chercher = (type: "" | "again", findPrevious = false) =>
    bus?.dispatch("find", {
      source: scene,
      type,
      query: q().trim(),
      caseSensitive: false,
      entireWord: false,
      highlightAll: true,
      findPrevious,
      matchDiacritics: false,
    });
  const ouvrirRecherche = () => {
    setCherche(true);
    champ?.focus();
    champ?.select();
  };
  const fermerRecherche = () => {
    setCherche(false);
    setQ("");
    bus?.dispatch("findbarclose", { source: scene });
    scene.focus({ preventScroll: true });
  };
  createEffect(on(q, (t) => {
    const attente = setTimeout(() => t.trim() ? chercher("") : bus?.dispatch("findbarclose", { source: scene }), 200);
    onCleanup(() => clearTimeout(attente));
  }, { defer: true }));

  const surTouche = (e: KeyboardEvent) => {
    if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "f") {
      e.preventDefault();
      return ouvrirRecherche();
    }
    if (toucheZoom(e, parCran, regler) || e.ctrlKey || e.metaKey || e.altKey) return;
    // En largeur, une flèche ne sert à rien d'autre.
    const pas = scene.scrollWidth <= scene.clientWidth ? { ArrowLeft: -1, ArrowRight: 1 }[e.key] : undefined;
    const vers = pas ? page() + pas : { Home: 1, End: pages() }[e.key];
    if (vers === undefined) return;
    e.preventDefault();
    allerPage(vers);
  };

  return (
    <>
      <BarreOutils f={f}>
        <Show when={pages() > 0}>
          <span class="fichier-pages" role="group" aria-label="Pages">
            <span class="fichier-retourne">
              <Bouton nom="chevron" libelle="Page précédente" disabled={page() <= 1} onClick={() => allerPage(page() - 1)} />
            </span>
            <input
              class="mono"
              aria-label="Page"
              inputmode="numeric"
              value={page()}
              onFocus={(e) => e.currentTarget.select()}
              onChange={(e) => {
                allerPage(Number(e.currentTarget.value));
                // Un numéro qui n'existe pas : on reste, et le champ le dit.
                e.currentTarget.value = String(page());
              }}
            />
            <span class="muted mono">/ {pages()}</span>
            <Bouton nom="chevron" libelle="Page suivante" disabled={page() >= pages()} onClick={() => allerPage(page() + 1)} />
          </span>
          <CommandesZoom echelle={echelle()} zoom={zoom()} onCran={parCran} onZoom={regler} />
          <Bouton nom="recherche" libelle="Chercher dans le texte" touche="Ctrl+F" actif={cherche()} onClick={() => (cherche() ? fermerRecherche() : ouvrirRecherche())} />
        </Show>
      </BarreOutils>
      <Show when={cherche()}>
        <div class="fichier-cherche" role="search">
          <span class="code-champ">
            <Icone nom="recherche" taille={14} />
            <input
              ref={(e) => {
                champ = e;
                queueMicrotask(() => e.focus());
              }}
              type="search"
              aria-label="Chercher dans le PDF"
              placeholder="Chercher"
              value={q()}
              onInput={(e) => setQ(e.currentTarget.value)}
              on:keydown={(e: KeyboardEvent) => {
                if (e.key !== "Enter" && e.key !== "Escape") return;
                e.preventDefault();
                if (e.key === "Escape") fermerRecherche();
                else if (q().trim()) chercher("again", e.shiftKey);
              }}
            />
          </span>
          <span class="muted small" role="status">
            {!q().trim() ? "" : trouve().total > 0 ? `${trouve().current} sur ${trouve().total}` : enCours() ? "Recherche…" : "Rien"}
          </span>
          <span class="fichier-retourne">
            <Bouton nom="chevron" libelle="Précédent" touche="Maj+Entrée" disabled={trouve().total === 0} onClick={() => chercher("again", true)} />
          </span>
          <Bouton nom="chevron" libelle="Suivant" touche="Entrée" disabled={trouve().total === 0} onClick={() => chercher("again")} />
          <Bouton nom="fermer" libelle="Fermer la recherche" onClick={fermerRecherche} />
        </div>
      </Show>
      <Show when={erreur()}>
        <Attente erreur={erreur()} onReessayer={() => void ouvrir()} />
      </Show>
      <Show when={abime()}>
        <Rien icone="document" titre="Ce PDF ne se lit pas.">
          <p>Il est peut-être abîmé, ou encore en train de s'écrire.</p>
          <Telecharger f={f} />
        </Rien>
      </Show>
      <Show when={secret()}>{(s) => <MotDePasse refuse={s().refuse} donner={s().donner} />}</Show>
      <Show when={pages() === 0 && !erreur() && !abime() && !secret()}>
        <p class="code-attente">Chargement…</p>
      </Show>
      {/* La visionneuse veut un conteneur posé en absolu, toujours là. */}
      <div class="fichier-pdf" hidden={pages() === 0}>
        <div ref={scene} class="fichier-scene" role="region" aria-label={`Pages de ${nomDe(f.chemin)}`} tabindex="0" on:keydown={surTouche}>
          <div class="pdfViewer" />
        </div>
      </div>
    </>
  );
}

function MotDePasse(props: { refuse: boolean; donner: (mot: string) => void }) {
  let champ!: HTMLInputElement;
  return (
    <form
      class="code-rien fichier-rien"
      onSubmit={(e) => {
        e.preventDefault();
        if (champ.value) props.donner(champ.value);
      }}
    >
      <Icone nom="document" taille={26} />
      <strong>Ce PDF demande un mot de passe.</strong>
      <input ref={champ} type="password" aria-label="Mot de passe du PDF" autocomplete="off" aria-invalid={props.refuse} />
      <Show when={props.refuse}>
        <p class="error small" role="alert">
          Ce n'est pas le bon.
        </p>
      </Show>
      <button class="court primary" type="submit">
        Ouvrir
      </button>
    </form>
  );
}
