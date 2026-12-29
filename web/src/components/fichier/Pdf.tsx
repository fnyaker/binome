// Un PDF (docs/fichier.md § 1) : ses pages en défilement continu, son texte à
// sélectionner, le zoom et la recherche. Réécrit, il se recharge à la même page.

import type { PDFDocumentLoadingTask } from "pdfjs-dist";
import type { EventBus, PDFFindController, PDFLinkService, PDFViewer } from "pdfjs-dist/web/pdf_viewer.mjs";
import { For, Show, createEffect, createSignal, on, onCleanup, onMount } from "solid-js";
import { Portal } from "solid-js/web";

import { type Lieu, type Morceau, coupe, texteDansZone } from "../../annotations";
import { nomDe } from "../../code";
import { type Zoom, cran } from "../../loupe";
import Icone from "../Icone";
import { type ContexteFichier, creerPlace } from "./contexte";
import { COTE_MAX, enPng } from "./decoupe";
import { AvisFormulaire, creerFormulaire } from "./Formulaire";
import { Attente } from "./Image";
import { BarreOutils, Bouton, CommandesZoom, Rien, Telecharger, toucheZoom } from "./Outils";
import { chargerPdfjs, ouvrirPdf } from "./pdfjs";
import { BoutonAnnoter, InviteTrace, Zones, creerTrace } from "./Zones";
import { tr } from "../../langues/langue";

/** Une zone se découpe à cette échelle : assez pour lire les petits caractères. */
const NETTETE = 3;

interface Place {
  pageNumber: number;
  left: number;
  top: number;
}

const enPdfjs = (z: Zoom | undefined) => (z === "page" ? "page-fit" : typeof z === "number" ? String(z) : "page-width");

/** `adresse` : le PDF d'un document converti, au lieu du fichier lui-même. */
export default function VuePdf(props: { f: ContexteFichier; adresse?: string }) {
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
  const adresse = () => props.adresse ?? f.api.adresse(f.chemin, f.source(), f.infos().empreinte);
  const formulaire = creerFormulaire(f, !props.adresse && f.annotable() && f.infos().ecriture, () => void ouvrir());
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
    const empreinte = f.infos().empreinte;
    let nouvelle: PDFDocumentLoadingTask | undefined;
    try {
      const { pdfjs, vues } = await chargerPdfjs();
      if (n !== tour) return;
      nouvelle = ouvrirPdf(pdfjs, adresse());
      nouvelle.onPassword = (donner: (mot: string) => void, raison: number) =>
        n === tour && setSecret({ refuse: raison === pdfjs.PasswordResponses.INCORRECT_PASSWORD, donner });
      const doc = await nouvelle.promise;
      if (n !== tour) return void nouvelle.destroy();
      setSecret(null);
      await formulaire.poser(doc, empreinte);
      if (n !== tour) return void nouvelle.destroy();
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
        if (tache) f.dire(tr("Ce PDF est en train de changer : tu vois encore le précédent."));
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
      annotationMode: formulaire.possible ? pdfjs.AnnotationMode.ENABLE_FORMS : pdfjs.AnnotationMode.ENABLE,
      annotationEditorMode: pdfjs.AnnotationEditorType.DISABLE,
      removePageBorders: true,
    });
    liens.setViewer(vue);
    bus.on("pagerendered", ({ pageNumber: n, source: s }: { pageNumber: number; source: { div: HTMLElement } }) => {
      // Une page redessinée jette ce qu'elle ne connaît pas : le calque s'y remet.
      const calque = calques().get(n) ?? Object.assign(document.createElement("div"), { className: "fichier-calque" });
      s.div.append(calque);
      if (!calques().has(n)) setCalques((c) => new Map(c).set(n, calque));
    });
    bus.on("annotationlayerrendered", ({ source: s }: { source: { div: HTMLElement } }) => formulaire.remettre(s.div));
    bus.on("pagesinit", () => {
      setCalques(new Map());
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
  createEffect(on(adresse, () => void ouvrir()));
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

  // ---- Annoter -----------------------------------------------------------------------

  const [calques, setCalques] = createSignal<ReadonlyMap<number, HTMLElement>>(new Map());
  const trace = creerTrace(f, (e) => {
    const el = (e.target as Element).closest<HTMLElement>(".page");
    return el && { el, page: Number(el.dataset.pageNumber) };
  });
  const laPage = async (ou: Lieu) => (await tache!.promise).getPage(ou.page ?? 1);
  const extrait = async (ou: Lieu) => {
    const [p, { pdfjs }] = [await laPage(ou), await chargerPdfjs()];
    const { width, height, transform } = p.getViewport({ scale: 1 });
    const { items } = await p.getTextContent();
    const morceaux = items.flatMap((i): Morceau[] => {
      if (!("str" in i) || !i.str.trim()) return [];
      const m = pdfjs.Util.transform(transform, i.transform);
      return [{ x: m[4] / width, y: (m[5] - i.height) / height, w: i.width / width, h: i.height / height, texte: i.str }];
    });
    return texteDansZone(morceaux, ou.zone);
  };
  const image = async (ou: Lieu) => {
    const p = await laPage(ou);
    const { width, height } = p.getViewport({ scale: 1 });
    const nette = coupe(ou.zone, width * NETTETE, height * NETTETE, COTE_MAX);
    const scale = (NETTETE * nette.L) / nette.w;
    const r = coupe(ou.zone, width * scale, height * scale, COTE_MAX);
    const canvas = Object.assign(document.createElement("canvas"), { width: r.L, height: r.H });
    await p.render({ canvas, viewport: p.getViewport({ scale, offsetX: -r.x, offsetY: -r.y }) }).promise;
    return enPng(canvas);
  };
  onMount(() => onCleanup(f.annoter.poserVue({ etendue: () => ({ pages: pages() || undefined }), extrait, image })));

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
    if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "s" && formulaire.rempli()) {
      e.preventDefault();
      return void formulaire.enregistrer();
    }
    if (toucheZoom(e, parCran, regler) || e.ctrlKey || e.metaKey || e.altKey) return;
    // Dans un champ du formulaire, les flèches sont à lui.
    if ((e.target as Element).matches("input, textarea, select")) return;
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
          <span class="fichier-pages" role="group" aria-label={tr("Pages")}>
            <span class="fichier-retourne">
              <Bouton nom="chevron" libelle={tr("Page précédente")} disabled={page() <= 1} onClick={() => allerPage(page() - 1)} />
            </span>
            <input
              class="mono"
              aria-label={tr("Page")}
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
            <Bouton nom="chevron" libelle={tr("Page suivante")} disabled={page() >= pages()} onClick={() => allerPage(page() + 1)} />
          </span>
          <CommandesZoom echelle={echelle()} zoom={zoom()} onCran={parCran} onZoom={regler} />
          <Bouton nom="recherche" libelle={tr("Chercher dans le texte")} touche="Ctrl+F" actif={cherche()} onClick={() => (cherche() ? fermerRecherche() : ouvrirRecherche())} />
          <BoutonAnnoter f={f} />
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
              aria-label={tr("Chercher dans le PDF")}
              placeholder={tr("Chercher")}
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
            {!q().trim() ? "" : trouve().total > 0 ? tr("{current} sur {total}", { current: trouve().current, total: trouve().total }) : enCours() ? tr("Recherche…") : tr("Rien")}
          </span>
          <span class="fichier-retourne">
            <Bouton nom="chevron" libelle={tr("Précédent")} touche="Maj+Entrée" disabled={trouve().total === 0} onClick={() => chercher("again", true)} />
          </span>
          <Bouton nom="chevron" libelle={tr("Suivant")} touche="Entrée" disabled={trouve().total === 0} onClick={() => chercher("again")} />
          <Bouton nom="fermer" libelle={tr("Fermer la recherche")} onClick={fermerRecherche} />
        </div>
      </Show>
      <AvisFormulaire formulaire={formulaire} />
      <InviteTrace f={f} tout={tr("Toute la page")} lieu={() => ({ page: page() })} />
      <Show when={erreur()}>
        <Attente erreur={erreur()} onReessayer={() => void ouvrir()} />
      </Show>
      <Show when={abime()}>
        <Rien icone="document" titre={tr("Ce PDF ne se lit pas.")}>
          <p>{tr("Il est peut-être abîmé, ou encore en train de s'écrire.")}</p>
          <Telecharger f={f} />
        </Rien>
      </Show>
      <Show when={secret()}>{(s) => <MotDePasse refuse={s().refuse} donner={s().donner} />}</Show>
      <Show when={pages() === 0 && !erreur() && !abime() && !secret()}>
        <p class="code-attente">{tr("Chargement…")}</p>
      </Show>
      {/* La visionneuse veut un conteneur posé en absolu, toujours là. */}
      <div class="fichier-pdf" hidden={pages() === 0}>
        <div
          ref={scene}
          class="fichier-scene"
          classList={{ trace: f.annoter.trace() }}
          role="region"
          aria-label={tr("Pages de {nomDe}", { nomDe: nomDe(f.chemin) })}
          tabindex="0"
          on:keydown={surTouche}
          on:input={formulaire.saisie}
          on:change={formulaire.saisie}
          onPointerDown={trace.appui}
          onPointerMove={trace.trait}
          onPointerUp={trace.lache}
          onPointerCancel={trace.fin}
        >
          <div class="pdfViewer" />
        </div>
        <For each={[...calques().keys()]}>
          {(n) => (
            <Portal mount={calques().get(n)!}>
              <Zones f={f} page={n} tracee={trace.tracee()} />
            </Portal>
          )}
        </For>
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
      <strong>{tr("Ce PDF demande un mot de passe.")}</strong>
      <input ref={champ} type="password" aria-label={tr("Mot de passe du PDF")} autocomplete="off" aria-invalid={props.refuse} />
      <Show when={props.refuse}>
        <p class="error small" role="alert">{tr("Ce n'est pas le bon.")}</p>
      </Show>
      <button class="court primary" type="submit">{tr("Ouvrir")}</button>
    </form>
  );
}
