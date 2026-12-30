import type { LoroDoc } from "loro-crdt";
import { For, type JSX, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount, untrack } from "solid-js";

import { type IdAction, offrir } from "../actions";
import { type ModeleInfo, type ProjectAgent, actorColor, api } from "../api";
import { lireAppareil } from "../appareil";
import {
  VIDE,
  ajuster,
  avecContenu,
  boiteDe,
  cachee,
  cadreDe,
  estCadre,
  grouper,
  lecture,
  libres,
  membres,
  montrable,
  plier,
  pris,
  rejoindre,
} from "../cadres";
import { type ARanger, ranger } from "../cadresApi";
import { MODES_RESEAU_CARTES, type ModeReseau, modeCanevas } from "../cartes/droits";
import { TYPES, iconeDe, nommer } from "../cartes/liste";
import type { Permission } from "../chat";
import { SUITE_MS, peutDefiler } from "../defiler";
import { doigt, etroite } from "../ecran";
import {
  avisDossiers,
  dossiersDe,
  fichiersDe,
  imagesDe,
  nomCollage,
  porteDesFichiers,
  tailleDepot,
} from "../fichiers";
import { type Boite, CAMERA_DEPART, type Camera, type Point, ZOOM_MIN, creerGestes, toutVoir, zoomer } from "../gestes";
import { glisser, tenir } from "../glisser";
import { liaisonDe } from "../liaisonCode";
import { LIENS_MAX } from "../liens";
import { centrer, toutTient } from "../minicarte";
import { iconeModele } from "../modeles";
import { type Geste as GesteMolette, type Molette, creerMolette } from "../molette";
import { type AgentNomme, libelleObservation, observationsDe } from "../notifier";
import { ENVELOPPE, creerParcours } from "../parcours";
import { autour, boiteVue, chevauche, montrer, placeLibre, premiereVue } from "../place";
import { racines } from "../projets";
import { derniers, mettre, prendre } from "../presse";
import { creerRetenu } from "../retenu";
import { actionDe, avecTouches, regles, touchesVues } from "../raccourcis";
import { champActif, clavierLibre } from "../saisie";
import * as S from "../schema";
import { garder as garderSignet, retrouver } from "../signets";
import { type Ecriture, ProjectSync } from "../sync";
import { garderVue, vueGardee } from "../vues";
import ActionsCarte from "./ActionsCarte";
import AjouterAuProjet from "./AjouterAuProjet";
import Bibliotheque from "./Bibliotheque";
import Cadre from "./Cadre";
import { apercuDe } from "../apercu";
import { carteCode, estCode } from "../code";
import { estEquipe } from "../equipe";
import { carteTerminal, estTerminal } from "../terminal";
import { estTournoi } from "../tournoi";
import { estCarteFlux, estDesFlux } from "../flux/modele";
import { carteConnaissances, estConnaissances } from "../connaissances";
import { carteMethodes, estMethodes } from "../methodes";
import { estRecherche } from "../recherche";
import { estCroquis } from "../croquis";
import { estCarteImage } from "../image";
import { estFichier } from "../fichier";
import { estHublot } from "../hublot/carte";
import { estNavigateur } from "../navigateur";
import { estQualite } from "../qualite";
import AvisAccord from "./AvisAccord";
import ApercuVue from "./ApercuVue";
import CodeVue from "./CodeVue";
import ConnaissancesVue from "./ConnaissancesVue";
import MethodesVue from "./MethodesVue";
import RechercheVue from "./RechercheVue";
import CroquisVue from "./CroquisVue";
import ImageVue from "./ImageVue";
import FichierVue from "./FichierVue";
import EquipeVue from "./EquipeVue";
import TournoiVue from "./TournoiVue";
import NavigateurVue from "./NavigateurVue";
import QualiteVue from "./QualiteVue";
import CarteDesFlux from "./flux/FluxVue";
import CarteHublot from "./CarteHublot";
import CarteTerminal from "./CarteTerminal";
import CarteVue from "./CarteVue";
import Chemin from "./Chemin";
import EditeurCarte from "./EditeurCarte";
import Icone, { type NomIcone } from "./Icone";
import Liens from "./Liens";
import Marques, { creerLieux } from "./Marques";
import LigneDuTemps from "./LigneDuTemps";
import MenuBouton, { GesteMenu } from "./MenuBouton";
import MenuCanevas, { type Geste } from "./MenuCanevas";
import Minicarte from "./Minicarte";
import NotifierAgent from "./NotifierAgent";
import Raccourcis from "./Raccourcis";
import ReglagesCarte from "./ReglagesCarte";
import { GarderVue } from "./Signets";
import { creerListeModeles } from "./listeModeles";
import "../canevas.css";
import "../reperes.css";
import { tr, trn } from "../langues/langue";
import { dite } from "../touches-dites";

/** Ce que la barre d'outils flottante prend en bas de la vue, hors téléphone. */
const DOCK_PX = 72;
const NOTE = { w: 220, h: 140 };
const SOUS_CANEVAS = { w: 220, h: 130 };
const CARTE = { w: S.CARTE_LARGEUR, h: S.CARTE_HAUTEUR };
/** Ce que pousse une flèche du clavier. */
const PAS = 20;
/** En deçà, les actions d'une carte ne tiennent plus à côté de son titre. */
const CARTE_ETROITE = 320;
/** En deçà de ce zoom, le titre d'une carte ne se lit plus. */
const TITRE_LISIBLE = 0.6;


export default function Canvas(props: {
  sync: ProjectSync;
  canvasId: string;
  onNavigate: (id: string) => void;
  /** Sélection, tenue par ProjectView (partagée avec « Demander à l'agent »). */
  selected: string | null;
  onSelect: (id: string | null) => void;
  /** Joindre la sélection à un message pour un agent. */
  onAsk: (ids: string[]) => void;
  /** Les agents du projet (bouton « Notifier l'agent », marques « observé par »). */
  agents: ProjectAgent[];
  /** Le réseau des cartes du projet (ou de l'application) : celui des canevas
   * qui ne le règlent pas (docs/cartes.md § 6). */
  reseauDefaut: ModeReseau;
  /** Sur téléphone : ouvre un élément en plein écran, dans la vue Cartes. */
  onOuvrir: (id: string) => void;
  /** Un ajout au projet, fait ou défait, a changé ses agents. */
  onAgents: () => void;
  /** Un élément de ce canevas à amener sous les yeux. */
  viser?: { n: number; id: string } | null;
  /** Un signet à montrer, puis à oublier. */
  signet?: string | null;
  onSignet?: () => void;
  /** Montrer dans le fil une demande d'accord. */
  onVoirDemande: (p: Permission) => void;
  /** Le projet est archivé. */
  archive: boolean;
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
  // La ligne du temps est ouverte (docs/reperes.md § 5) : le passé cache le présent.
  const [revoir, setRevoir] = createSignal(false);

  /** La caméra qui montre tout le canevas. */
  const ensemble = () => {
    const r = viewport.getBoundingClientRect();
    return toutVoir(boites(), r.width, r.height - bas());
  };
  const bas = () => (revoir() ? (viewport.parentElement!.querySelector<HTMLElement>(".temps")?.offsetHeight ?? 0) : etroite() ? 0 : DOCK_PX);
  /** Ce que la vue montre, au-dessus de la barre d'outils. */
  const vue = (c = cam()) => {
    const r = viewport.getBoundingClientRect();
    return boiteVue(c, r.width, r.height - bas());
  };
  /** Amène la vue sur ces boîtes si elles n'y sont pas en entier. */
  const amener = (l: Boite[]) => {
    const r = viewport.getBoundingClientRect();
    if (l.length > 0) setCam(montrer(cam(), autour(l), { w: r.width, h: r.height, bas: bas() }));
  };
  /** Le navigateur défile pour montrer le curseur d'une carte à moitié cachée :
   * la caméra prend ce décalage, elle seule sait où est la vue. */
  const surDefilement = () => {
    const { scrollLeft, scrollTop } = viewport;
    if (scrollLeft === 0 && scrollTop === 0) return;
    viewport.scrollTo(0, 0);
    // Agrandie, la carte remplit la vue : rien à déplacer dessous.
    if (!agrandie()) setCam((c) => ({ ...c, x: c.x - scrollLeft, y: c.y - scrollTop }));
  };
  /** La vue d'un canevas jamais ouvert ici. */
  const premiere = () => {
    const r = viewport.getBoundingClientRect();
    // Un téléphone commence par la vue d'ensemble.
    return etroite() ? ensemble() : premiereVue(boites(), r.width, r.height - bas());
  };

  // Changement de canevas : on restaure sa caméra et on annonce sa présence.
  createEffect(
    on(
      () => props.canvasId,
      (id, prev) => {
        if (prev) garderVue(sync.projectId, prev, cam());
        // Une note écrite avant ne reprend pas le focus quand on revient à son canevas.
        setFocusId(null);
        setCam(vueGardee(sync.projectId, id) ?? premiere());
        props.onSelect(null);
        reduire();
        sync.presence({ canvas: id, selected: null });
      },
    ),
  );

  const ids = createMemo(() =>
    Object.keys(st.elements).filter((id) => st.elements[id].canvas === props.canvasId),
  );
  /** Sauf ce que cachent les cadres pliés. */
  const visibles = createMemo(() => ids().filter((id) => !cachee(st.elements, id)));
  const boites = (): Boite[] => visibles().map((id) => boiteDe(st.elements[id]));
  const cadres = createMemo(() => ids().filter((id) => estCadre(st.elements[id])));
  /** Le rang de chaque élément, du fond au devant : les cadres, les liens, puis
   * les autres (`z`, puis l'ordre du document). */
  const rangs = createMemo(() => {
    const parRang = (l: string[]) => [...l].sort((a, b) => (st.elements[a].z ?? 0) - (st.elements[b].z ?? 0));
    const autres = parRang(ids().filter((id) => !estCadre(st.elements[id])));
    return new Map([...parRang(cadres()).map((id, i) => [id, i] as const), ...autres.map((id, i) => [id, cadres().length + 1 + i] as const)]);
  });
  const placeDe = (l: string[]) => l.map((id) => boiteDe(st.elements[id]));

  // ---- Sélection : l'élément choisi, et ceux qu'on lui ajoute (Maj) ---------

  const [ajoutes, setAjoutes] = createSignal<string[]>([]);
  /** Tous les éléments choisis ; le premier est celui de ProjectView. */
  const choisis = createMemo(() => {
    const id = selected();
    return id ? [id, ...ajoutes()].filter((x) => st.elements[x]?.canvas === props.canvasId && !cachee(st.elements, x)) : [];
  });
  const choisir = (l: string[]) => {
    props.onSelect(l[0] ?? null);
    setAjoutes(l.slice(1));
    sync.presence({ selected: l[0] ?? null });
  };
  const select = (id: string | null) => choisir(id ? [id] : []);
  const basculer = (id: string) =>
    choisir(choisis().includes(id) ? choisis().filter((x) => x !== id) : [...choisis(), id]);

  const choisirUn = (id: string, ajouter: boolean) => {
    if (ajouter) basculer(id);
    // Un élément d'un groupe choisi : tout le groupe reste, pour bouger ensemble.
    else if (!choisis().includes(id)) select(id);
  };

  createEffect(
    on(
      () => props.viser?.n,
      () => {
        const vise = props.viser?.id;
        if (!vise || !st.elements[vise]) return;
        setRevoir(false);
        if (agrandie() !== vise) reduire();
        // On va la voir : son cadre se déplie. En lecture seule, on montre le cadre.
        if (cachee(st.elements, vise)) sync.edit((d) => plier(d, cadreDe(st.elements, vise)!, false), tr("cadre déplié"));
        const id = montrable(st.elements, vise);
        zoomerSur([id]);
        select(id);
      },
      { defer: true },
    ),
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

  // ---- Pan, zoom, création ----------------------------------------------

  const isBackground = (t: EventTarget | null) =>
    t instanceof HTMLElement && (t === viewport || t.classList.contains("world"));

  const quitterChamp = () => (document.activeElement as HTMLElement | null)?.blur();
  let pan: { x: number; y: number; cx: number; cy: number } | null = null;
  // Le cadre tiré avec Maj : ce qu'il touche est choisi.
  const [lasso, setLasso] = createSignal<Boite | null>(null);
  let coin: Point | null = null;
  // Tant que le bouton est tenu, une carte survolée ne prend pas les
  // mouvements : son cadre est une autre page, le geste s'y arrêterait.
  const tenu = (e: PointerEvent) => e.pointerType !== "touch" && viewport.classList.toggle("tenu", e.buttons > 0);
  const onPointerDown = (e: PointerEvent) => {
    if (e.pointerType === "touch") return; // voir « Au doigt »
    if (!isBackground(e.target) || e.button !== 0) return;
    quitterChamp();
    if (e.shiftKey && !revoir()) coin = toWorld(e.clientX, e.clientY);
    else {
      select(null);
      pan = { x: e.clientX, y: e.clientY, cx: cam().x, cy: cam().y };
    }
    viewport.setPointerCapture(e.pointerId);
  };
  /** Le bouton du milieu déplace la vue, même par-dessus un élément. */
  const boutonDuMilieu = (e: PointerEvent) => {
    if (e.button !== 1 || agrandie() || (e.target as Element).closest("[data-main]")) return;
    e.stopPropagation();
    pan = { x: e.clientX, y: e.clientY, cx: cam().x, cy: cam().y };
    viewport.setPointerCapture(e.pointerId);
  };
  /** Ni défilement automatique, ni collage du texte sélectionné, que Linux fait
   * au lâcher (une note de plus). Retenir `pointerdown` ne suffit pas : les
   * événements de souris ne partiraient plus, et le collage resterait. */
  const sourisDuMilieu = (e: MouseEvent) => {
    if (e.button === 1 && !agrandie()) e.preventDefault();
  };
  const onPointerMove = (e: PointerEvent) => {
    if (coin) {
      const p = toWorld(e.clientX, e.clientY);
      setLasso(autour([{ ...coin, w: 0, h: 0 }, { ...p, w: 0, h: 0 }]));
    } else if (pan) {
      setCam({ ...cam(), x: pan.cx + e.clientX - pan.x, y: pan.cy + e.clientY - pan.y });
    }
    const w = toWorld(e.clientX, e.clientY);
    sync.presence({ canvas: props.canvasId, x: Math.round(w.x), y: Math.round(w.y) });
  };
  const onPointerUp = () => {
    const cadre = lasso();
    if (cadre) choisir([...new Set([...choisis(), ...visibles().filter((id) => pris(st.elements, id, cadre))])]);
    pan = null;
    coin = null;
    setLasso(null);
  };

  // ---- Molette et touchpad (molette.ts) -------------------------------------

  const molette = creerMolette();
  let finGlisse: ReturnType<typeof setTimeout> | undefined;
  // Pendant que la vue glisse, les cartes qui passent sous le pointeur ne
  // prennent pas le geste (canevas.css) ; la souris qui bouge les lui rend.
  const finirGlisse = () => viewport.classList.remove("glisse");
  const appliquer = (g: GesteMolette, ou: { clientX: number; clientY: number }) => {
    if (agrandie()) return;
    const c = cam();
    if (g.sorte === "vue") {
      setCam({ ...c, x: c.x - g.dx, y: c.y - g.dy });
      viewport.classList.add("glisse");
      clearTimeout(finGlisse);
      finGlisse = setTimeout(finirGlisse, SUITE_MS);
    } else if (g.sorte === "zoom") {
      const r = viewport.getBoundingClientRect();
      // Une vue d'ensemble, plus petite que le minimum, ne saute pas.
      setCam(zoomer(c, ou.clientX - r.left, ou.clientY - r.top, c.z * g.facteur, Math.min(ZOOM_MIN, c.z)));
    }
  };
  const onWheel = (e: WheelEvent) => {
    const champ = e.target as HTMLElement;
    const g = molette(e, lireAppareil().molette, () => peutDefiler(champ, viewport, e.deltaX, e.deltaY));
    if (g.sorte === "champ") return;
    // Le texte long d'une note en cours de saisie défile sous la molette.
    if (g.sorte === "zoom" && !(e.ctrlKey || e.metaKey) && champ === document.activeElement && champ.scrollHeight > champ.clientHeight)
      return;
    e.preventDefault();
    appliquer(g, e);
  };
  /** Ce qu'une carte n'a pas fait sien (CarteVue.tsx). */
  const surMoletteCarte = (e: Event) => {
    const m = (e as CustomEvent<Molette & { clientX: number; clientY: number }>).detail;
    const g = molette(m, lireAppareil().molette, () => false);
    // Comme avant, la molette seule au-dessus d'une carte ne zoome pas.
    if (g.sorte !== "zoom" || m.ctrlKey || m.metaKey) appliquer(g, m);
  };

  // ---- Au doigt (docs/telephone.md) ---------------------------------------

  // « Déplacer » : l'élément choisi suit le doigt sans appui long.
  const [deplacer, setDeplacer] = createSignal(false);
  // L'élément que tient le doigt.
  const [saisi, setSaisi] = createSignal<string | null>(null);
  // Les cadres où tomberait ce qu'on tient, au doigt ou à la souris.
  const [cibles, setCibles] = createSignal<string[]>([]);
  let parDoigt = false;
  let taille = false;
  const gestes = creerGestes({
    camera: cam,
    poserCamera: setCam,
    saisir: (id) => {
      setSaisi(id);
      navigator.vibrate?.(10);
      const prise = tenir(sync, [id], taille ? "resize" : "move", () => cam().z, setCibles);
      return { bouger: prise.bouger, finir: () => (prise.finir(), setSaisi(null)) };
    },
  });
  const elementDe = (t: EventTarget | null) => (t as Element).closest<HTMLElement>(ENVELOPPE)?.dataset.id ?? null;
  const auDoigt = (f: (e: PointerEvent, p: Point) => void) => (e: PointerEvent) => {
    // Sur la feuille d'un croquis, le doigt dessine ; sur un bureau qu'on a en main, il agit.
    if (e.pointerType !== "touch" || agrandie() || (e.target as Element).closest("[data-dessin], [data-main]")) return;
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
  /** Remplit la vue avec ces éléments, sans dépasser 100 %. */
  const zoomerSur = (l: string[]) => {
    const r = viewport.getBoundingClientRect();
    setCam(toutVoir(placeDe(l), r.width, r.height - bas()));
  };
  const choisie = () => choisis().length > 0;
  const zoomerAuCentre = (facteur: number) => {
    const r = viewport.getBoundingClientRect();
    setCam(zoomer(cam(), r.width / 2, r.height / 2, cam().z * facteur, 0.1));
  };
  const centPourCent = () => zoomerAuCentre(1 / cam().z);
  /** Rien de visible, alors que le canevas a quelque chose. */
  const [pret, setPret] = createSignal(false);
  const horsVue = createMemo(() => {
    if (!pret()) return false;
    const v = vue(cam());
    return v.w > 0 && visibles().length > 0 && !agrandie() && !boites().some((b) => chevauche(b, v, 0));
  });

  // Ce qu'on pose va à une place libre près de ce qu'on regarde, et la vue le
  // montre. `creer` rend les ids posés ; ils sont choisis, devant les autres.
  const milieu = () => (({ x, y, w, h }) => ({ x: x + w / 2, y: y + h / 2 }))(vue());
  /** Ce qu'on ne couvre pas ; le cadre où l'on pose n'en est pas. */
  const obstacles = (c = milieu()): Boite[] =>
    placeDe(
      visibles().filter((id) => {
        const e = st.elements[id];
        return !estCadre(e) || e.plie || !chevauche(e, { ...c, w: 0, h: 0 }, 0);
      }),
    );
  const libre = ({ w, h }: { w: number; h: number }, centre?: Point, occupees = obstacles(centre)) => {
    const v = vue();
    const c = centre ?? milieu();
    return placeLibre(occupees, { x: Math.round(c.x - w / 2), y: Math.round(c.y - h / 2), w, h }, v);
  };
  const poser = (resume: string, creer: (d: LoroDoc) => string[]) => {
    let neufs: string[] = [];
    sync.edit((d) => {
      neufs = creer(d);
      S.empiler(d, neufs, true);
    }, resume);
    // Lecture seule : rien n'a été écrit.
    neufs = neufs.filter((id) => st.elements[id]);
    // Un cadre emporte son contenu : il suffit de choisir le cadre.
    choisir(neufs.filter((id) => !neufs.includes(cadreDe(st.elements, id)!)));
    amener(placeDe(neufs));
    return neufs;
  };

  const addNote = (p: Point = libre(NOTE), texte = "") => {
    const [id] = poser(tr("nouvelle note"), (d) => [S.createNote(d, props.canvasId, p.x, p.y, texte)]);
    if (id && !texte) setFocusId(id);
  };
  const onDblClick = (e: MouseEvent) => {
    if (!isBackground(e.target) || e.shiftKey || revoir()) return;
    const w = toWorld(e.clientX, e.clientY);
    addNote({ x: w.x - 110, y: w.y - 20 });
  };
  const addSubcanvas = () => {
    const p = libre(SOUS_CANEVAS);
    const [id] = poser(tr("nouveau sous-canevas"), (d) => [
      S.createSubcanvas(d, props.canvasId, tr("Sous-canevas"), p.x, p.y).portal,
    ]);
    // Son nom se tape tout de suite.
    if (id) setFocusId(id);
  };

  // ---- Supprimer, dupliquer, copier, coller, ranger -------------------------

  // Ce qu'un geste vient de faire de brusque, et de quoi revenir en arrière ;
  // il s'efface au geste suivant, qu'« Annuler » viserait à sa place.
  const [avisGeste, setAvisGeste] = createSignal<string | null>(null);
  onCleanup(sync.doc.subscribeLocalUpdates(() => setAvisGeste(null)));
  const supprimer = (l: string[]) => {
    if (l.length === 0 || sync.readOnly()) return;
    const premier = st.elements[l[0]];
    const rendus = membres(st.elements, l[0]).length;
    const dedans = premier.target ? S.contenuDe(st, premier.target) : 0;
    const FAITS: Record<string, string> = {
      portal: tr("Sous-canevas supprimé"),
      cadre: tr("Cadre supprimé"),
      carte: tr("Carte supprimée"),
      note: tr("Note supprimée"),
    };
    const fait = apercuDe(premier) ? tr("Aperçu supprimé") : (FAITS[premier.kind] ?? FAITS.note);
    const quoi =
      l.length > 1
        ? tr("{n} éléments supprimés", { n: l.length })
        : dedans > 0
          ? trn(dedans, "{fait} avec {n} élément", "{fait} avec {n} éléments", { fait })
          : rendus > 0
            ? trn(rendus, "{fait}, son contenu reste ({n} élément)", "{fait}, son contenu reste ({n} éléments)", { fait })
            : fait;
    sync.edit((d) => {
      // Un portail emporte son sous-canevas : un autre portail a pu partir avec.
      for (const id of l) if (d.getMap("elements").get(id)) S.removeElement(d, id);
    }, tr("suppression"));
    select(null);
    setAvisGeste(`${quoi}.`);
  };
  /** Pose des copies au plus près de `centre`, ensemble. */
  const collerCopies = (copies: S.Copie[], resume: string, centre?: Point) => {
    if (copies.length === 0) return;
    const b = autour(copies.map((c) => c.element));
    // Un cadre se pose à côté des autres, jamais dans l'un d'eux.
    const p = libre(b, centre, copies.some((c) => estCadre(c.element)) ? boites() : undefined);
    poser(resume, (d) => S.coller(d, props.canvasId, copies, Math.round(p.x - b.x), Math.round(p.y - b.y)));
  };
  const dupliquer = (l: string[]) => {
    if (l.length === 0) return;
    const b = autour(placeDe(l));
    collerCopies(S.copier(st, l), tr("duplication"), { x: b.x + b.w / 2, y: b.y + b.h / 2 });
  };
  const empiler = (l: string[], devant: boolean) => {
    sync.edit((d) => S.empiler(d, l, devant), devant ? tr("mis devant") : tr("mis derrière"));
  };
  const pousser = (l: string[], dx: number, dy: number) => {
    const tous = avecContenu(st.elements, l);
    sync.edit((d) => {
      for (const id of tous) S.moveElement(d, id, st.elements[id].x + dx, st.elements[id].y + dy);
      rejoindre(d, tous);
    }, tr("déplacement"), "flèches");
  };

  // ---- Cadres, rangement, signets (docs/reperes.md § 2 et 3) ----------------

  /** Un cadre autour du choix ; son titre se tape tout de suite. */
  const encadrer = (l: string[]) => {
    const [id] = poser(tr("cadre ajouté"), (d) => [grouper(d, props.canvasId, libres(st.elements, l))].filter((c) => c !== null));
    if (id) setFocusId(id);
  };
  const poserCadre = (p: Point) => {
    const [id] = poser(tr("cadre ajouté"), (d) => [S.createElement(d, props.canvasId, "cadre", p.x, p.y, VIDE.w, VIDE.h, "")]);
    if (id) setFocusId(id);
  };
  // Ce qu'un geste dit sans rien à annuler.
  const [avisDit, setAvisDit] = createSignal<string | null>(null);
  onCleanup(sync.doc.subscribeLocalUpdates(() => setAvisDit(null)));
  /** Le moteur range, en un geste qui s'annule d'un coup. */
  const mettreEnRangs = async (quoi: ARanger) => {
    setAvisDit(null);
    try {
      const r = await ranger(sync.projectId, quoi);
      if (JSON.stringify(r.avant) === JSON.stringify(r.apres)) return void setAvisDit(tr("Tout est déjà rangé."));
      await sync.pose(r.elements, r);
      setAvisGeste(tr("Rangé."));
      // Ce qui vient d'être rangé a pu quitter la vue.
      amener("canevas" in quoi ? boites() : placeDe("cadre" in quoi ? [quoi.cadre] : quoi.elements));
    } catch (e) {
      setAvisDepot((e as Error).message);
    }
  };
  const gestesCadre = (id: string): Geste[] => [
    ...(membres(st.elements, id).length > 0
      ? [
          { libelle: tr("Ajuster au contenu"), agir: () => sync.edit((d) => ajuster(d, id), tr("cadre ajusté")) },
          { libelle: tr("Ranger son contenu"), agir: () => void mettreEnRangs({ cadre: id }) },
        ]
      : []),
    { libelle: tr("Supprimer le cadre"), agir: () => supprimer([id]) },
    ...(membres(st.elements, id).length > 0
      ? [{ libelle: tr("Supprimer avec son contenu"), agir: () => supprimer(avecContenu(st.elements, [id])) }]
      : []),
  ];
  const [aGarder, setAGarder] = createSignal(false);
  createEffect(() => {
    const s = props.signet && st.signets?.[props.signet];
    if (!s || s.canevas !== props.canvasId) return;
    const r = viewport.getBoundingClientRect();
    setRevoir(false);
    reduire();
    setCam(retrouver(s, r.width, r.height - bas()));
    props.onSignet?.();
  });
  const [minicarte, setMinicarte] = creerRetenu("minicarte");
  const [minicarteTenue, setMinicarteTenue] = createSignal(false);
  /** Une partie du canevas est hors de la vue : la minicarte sert. */
  const deborde = createMemo(() => pret() && !etroite() && !toutTient(boites(), vue()));
  const [tousLesLiens, setTousLesLiens] = creerRetenu("liens");
  const [liensEnTrop, setLiensEnTrop] = createSignal(0);
  const auTravail = creerLieux(sync, () => props.agents, () => props.canvasId);

  // ---- Au clavier (docs/reperes.md § 7) -------------------------------------

  let [avant, apres]: HTMLSpanElement[] = [];
  const parcours = creerParcours({
    vue: () => viewport,
    bornes: () => [avant, apres],
    ordre: () => lecture(st.elements, visibles()),
    choisi: () => choisis()[0],
    choisir: (id) => {
      select(id);
      amener(placeDe([id]));
    },
    ouvrir: (id) => {
      const cible = st.elements[id].target;
      if (cible) props.onNavigate(cible);
      return !!cible;
    },
  });

  // ---- Ce que les agents écrivent -------------------------------------------

  // Dit en direct, avec de quoi aller voir et annuler. Les écritures d'un même
  // agent se suivent dans le même avis jusqu'à ce qu'on le ferme.
  const [agent, setAgent] = createSignal<{ id: string; nom: string; ecritures: Ecriture[] } | null>(null);
  onCleanup(
    sync.surEcritures((e) => {
      if (sync.touches([e]).length === 0) return;
      setAgent((a) => ({
        id: e.actor.id,
        nom: e.actor.name,
        ecritures: a?.id === e.actor.id ? [...a.ecritures, e] : [e],
      }));
    }),
  );
  const ditAgent = (l: Ecriture[]) => (l.length === 1 ? l[0].summary : tr("{length} modifications", { length: l.length }));
  /** Ce qui reste des éléments touchés, sur le canevas ouvert ou à défaut un autre. */
  const touchesAgent = () => {
    const l = sync.touches(agent()?.ecritures ?? []).filter((id) => st.elements[id]);
    const ici = l.filter((id) => st.elements[id].canvas === props.canvasId);
    return ici.length > 0 ? ici : l.filter((id) => st.elements[id].canvas === st.elements[l[0]].canvas);
  };
  const voirAgent = () => {
    const l = touchesAgent();
    if (l.length === 0) return;
    const la = st.elements[l[0]].canvas;
    if (la !== props.canvasId) props.onNavigate(la);
    const vus = [...new Set(l.map((id) => montrable(st.elements, id)))];
    choisir(vus);
    amener(placeDe(vus));
  };
  const annulerAgent = () => {
    const l = agent()!.ecritures;
    setAgent(null);
    sync.annulerEcritures(l);
  };

  // ---- Cartes ---------------------------------------------------------------

  const [codeDe, setCodeDe] = createSignal<string | null>(null);
  const addCarte = () => {
    const p = libre(CARTE);
    const [id] = poser(tr("nouvelle carte"), (d) => [S.createCarte(d, props.canvasId, p.x, p.y)]);
    if (id) setCodeDe(id);
  };
  const [modeles, relireModeles] = creerListeModeles(sync);
  const [bibliotheque, setBibliotheque] = createSignal(false);
  const [reglagesDe, setReglagesDe] = createSignal<string | null>(null);
  const poserModele = async (m: ModeleInfo, pose = () => {}) => {
    const { elements } = await api.modeles.poser(sync.projectId, m, {
      canevas: props.canvasId,
      ...libre({ w: m.largeur, h: m.hauteur }),
    });
    pose();
    await sync.pose(elements);
    choisir(elements);
    amener(elements.map((id) => st.elements[id]));
  };
  // Une option d'un modèle de projet (docs/modeles-de-projet.md § 5).
  const [ajout, setAjout] = createSignal(false);
  const montrerAjout = (ids: string[], texte: string) => {
    setAjout(false);
    setAvisGeste(texte);
    const tous = racines(st.elements, ids);
    if (tous.length === 0) return;
    const la = st.elements[tous[0]].canvas;
    if (la !== props.canvasId) props.onNavigate(la);
    const ici = tous.filter((id) => st.elements[id].canvas === la);
    choisir(ici);
    amener(ici.map((id) => st.elements[id]));
  };
  const livre = (id: string) => modeles.latest?.find((m) => m.niveau === "livre" && m.id === id);
  /** « Code », « Chercher » : va à cette carte du projet, ou pose son modèle. */
  const voir = async (id: string | null, modele: ModeleInfo) => {
    if (!id) return poserModele(modele).catch((e: Error) => void setAvisDepot(e.message));
    if (st.elements[id].canvas !== props.canvasId) props.onNavigate(st.elements[id].canvas);
    choisir([id]);
    amener([st.elements[id]]);
  };
  /** « Chercher » : la carte Connaissances, prête à recevoir une question. */
  const chercher = async (modele: ModeleInfo) => {
    await voir(carteConnaissances(st.elements, props.canvasId), modele);
    // Au doigt, prendre le focus ouvrirait le clavier.
    if (!doigt()) liaisonDe(sync).chercherDans(selected());
  };
  /** La carte Flux de ce canevas ; sans elle, on en pose une. */
  let poseFlux = false;
  const ouvrirFlux = async () => {
    const id = ids().find((x) => estCarteFlux(st.elements[x]));
    if (id) {
      select(id);
      return amener([st.elements[id]]);
    }
    // Le temps qu'elle arrive, un second clic n'en pose pas une autre.
    if (poseFlux) return;
    poseFlux = true;
    try {
      // Juste après l'ouverture du projet, la liste des modèles est encore en route.
      if (!livre("flux")) await relireModeles();
      const m = livre("flux");
      if (!m) throw new Error(tr("modèle introuvable"));
      await poserModele(m);
    } catch (e) {
      setAvisDepot(tr("La carte Flux ne s'est pas posée : {message}", { message: (e as Error).message }));
    } finally {
      poseFlux = false;
    }
  };
  const reseauDuCanevas = () => st.canvases[props.canvasId]?.cardNetwork ?? "";
  const reseauEffectif = () => modeCanevas(st.canvases, props.canvasId, props.reseauDefaut);
  const reglerReseau = (mode: string) =>
    sync.edit((d) => S.setCardNetwork(d, props.canvasId, mode || null), tr("réseau des cartes"));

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
    if (id && !visibles().includes(id)) reduire();
  });

  // ---- Déposer, coller ------------------------------------------------------

  /** Copie les fichiers dans le dossier de travail, une carte chacun, côte à côte près de `centre`. */
  const deposer = async (fichiers: File[], centre?: Point, nom: (f: File) => string = (f) => f.name) => {
    setAvisDepot(null);
    const dire = (avis: string) => setAvisDepot((a) => (a ? `${a} ${avis}` : avis));
    const prises = obstacles(centre);
    const depots = fichiers.map(async (f) => {
      const taille = tailleDepot(nom(f));
      const p = libre(taille, centre, prises);
      prises.push({ ...p, ...taille });
      try {
        return (await api.deposer(sync.projectId, f, nom(f), { canevas: props.canvasId, ...p })).carte;
      } catch (e) {
        dire(`${nom(f)} : ${(e as Error).message}`);
        return null;
      }
    });
    const cartes = (await Promise.all(depots)).filter((c) => c !== null);
    if (cartes.length === 0) return;
    await sync.pose(cartes);
    choisir(cartes);
    amener(cartes.map((id) => st.elements[id]));
  };
  const onDragOver = (e: DragEvent) => {
    if (!porteDesFichiers(e.dataTransfer) || revoir()) return;
    e.preventDefault();
    e.dataTransfer!.dropEffect = "copy";
    setSurvol(true);
  };
  const onDragLeave = (e: DragEvent) => {
    if (!(e.relatedTarget instanceof Node && (e.currentTarget as Node).contains(e.relatedTarget))) setSurvol(false);
  };
  const onDrop = (e: DragEvent) => {
    setSurvol(false);
    if (!porteDesFichiers(e.dataTransfer) || revoir()) return;
    e.preventDefault();
    void deposer(fichiersDe(e.dataTransfer), toWorld(e.clientX, e.clientY));
    setAvisDepot(avisDossiers(dossiersDe(e.dataTransfer)));
  };

  /** Le canevas a la main : ni saisie, ni fenêtre, ni carte agrandie. */
  const surCanevas = () => clavierLibre() && !agrandie();
  // Hors d'un champ, une image, des éléments ou un texte collés vont dans le canevas.
  const onPaste = (e: ClipboardEvent) => {
    if (!surCanevas() || !e.clipboardData) return;
    const images = imagesDe(e.clipboardData);
    const pris = prendre(e.clipboardData);
    if (images.length > 0) void deposer(images, undefined, nomCollage);
    else if (!pris) return;
    else if ("copies" in pris) collerCopies(pris.copies, tr("collage"));
    else addNote(undefined, pris.texte);
    e.preventDefault();
  };
  /** Copier ou couper les éléments choisis ; un texte sélectionné ailleurs passe d'abord. */
  const onCopy = (e: ClipboardEvent) => {
    if (!surCanevas() || choisis().length === 0 || !e.clipboardData || getSelection()?.toString()) return;
    e.preventDefault();
    mettre(e.clipboardData, S.copier(st, choisis()));
    if (e.type === "cut") supprimer(choisis());
  };

  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      // Une fenêtre ou un volet se ferme d'abord (fenetres.ts).
      if (document.querySelector('[role="dialog"], .menu-volet, .temps')) return;
      if (agrandie()) {
        e.preventDefault();
        return reduire();
      }
      // Puis le champ, qui rend la main à son élément, puis la sélection.
      const dans = document.activeElement?.closest<HTMLElement>(ENVELOPPE);
      if (dans && viewport.contains(dans) && dans !== document.activeElement) dans.focus({ preventScroll: true });
      else {
        if (viewport.contains(document.activeElement)) quitterChamp();
        if (!champActif()) select(null);
      }
      return;
    }
    if (e.key === "Tab" && !e.defaultPrevented && !e.ctrlKey && !e.altKey && !e.metaKey && !agrandie() && !revoir()) return parcours.tab(e);
    if (!surCanevas()) return;
    if (e.key === "Enter" && !e.altKey && parcours.entrer()) return e.preventDefault();
    const l = choisis();
    const fleche = !e.ctrlKey && !e.metaKey && !e.altKey && { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
    const demandee = actionDe(e, regles());
    const gestes: Partial<Record<IdAction, false | (() => void)>> = {
      toutChoisir: () => choisir(visibles()),
      dupliquer: () => dupliquer(l),
      grouper: () => encadrer(l),
      taille: centPourCent,
      supprimer: l.length > 0 && (() => supprimer(l)),
      toutVoir: () => setCam(ensemble()),
      zoomerChoix: l.length > 0 && (() => zoomerSur(l)),
      raccourcis: () => setAide(true),
    };
    const geste = demandee
      ? gestes[demandee]
      : fleche && l.length > 0 && !(document.activeElement instanceof HTMLButtonElement) && (() => pousser(l, fleche[0] * PAS, fleche[1] * PAS));
    if (!geste) return;
    e.preventDefault();
    geste();
  };

  // ---- Clic droit ------------------------------------------------------------

  const [aide, setAide] = createSignal(false);
  const [menu, setMenu] = createSignal<{ x: number; y: number; gestes: Geste[] } | null>(null);
  const gestesDe = (l: string[]): Geste[] => [
    ...(props.agents.length > 0 ? [{ libelle: tr("Demander à l'agent"), agir: () => props.onAsk(l) }] : []),
    { libelle: tr("Zoomer dessus"), touches: touchesVues("zoomerChoix"), agir: () => zoomerSur(l) },
    { libelle: tr("Dupliquer"), touches: touchesVues("dupliquer"), agir: () => dupliquer(l) },
    { libelle: tr("Copier"), touches: "Ctrl+C", agir: () => document.execCommand("copy") },
    ...(libres(st.elements, l).length > 0
      ? [{ libelle: tr("Grouper dans un cadre"), touches: touchesVues("grouper"), agir: () => encadrer(l) }]
      : []),
    ...(l.length > 1 ? [{ libelle: tr("Ranger"), agir: () => void mettreEnRangs({ elements: l }) }] : []),
    { libelle: tr("Mettre devant"), agir: () => empiler(l, true) },
    { libelle: tr("Mettre derrière"), agir: () => empiler(l, false) },
    ...(l.length === 1 && estCadre(st.elements[l[0]])
      ? gestesCadre(l[0])
      : [{ libelle: l.length > 1 ? tr("Supprimer les {n} éléments", { n: l.length }) : tr("Supprimer"), touches: touchesVues("supprimer"), agir: () => supprimer(l) }]),
  ];
  const gestesDuFond = (p: Point): Geste[] => [
    { libelle: tr("Nouvelle note ici"), touches: dite("Double-clic"), agir: () => addNote({ x: p.x - 110, y: p.y - 20 }) },
    { libelle: tr("Nouveau cadre ici"), agir: () => poserCadre(p) },
    ...(derniers().length > 0
      ? [{ libelle: tr("Coller"), touches: "Ctrl+V", agir: () => collerCopies(derniers(), tr("collage"), p) }]
      : []),
    ...(ids().length > 0
      ? [
          { libelle: tr("Tout choisir"), touches: touchesVues("toutChoisir"), agir: () => choisir(visibles()) },
          { libelle: tr("Tout ranger"), agir: () => void mettreEnRangs({ canevas: props.canvasId }) },
          { libelle: tr("Tout voir"), touches: touchesVues("toutVoir"), agir: () => setCam(ensemble()) },
        ]
      : []),
    { libelle: tr("Revenir à 100 %"), touches: touchesVues("taille"), agir: () => centPourCent() },
    ...(sync.readOnly() ? [] : [{ libelle: tr("Ajouter au projet…"), agir: () => setAjout(true) }]),
  ];
  /** Ce qui avait le focus avant d'appuyer : le clic droit le donne au champ visé. */
  let champAvant: Element | null = null;
  const onContextMenu = (e: MouseEvent) => {
    if (agrandie()) return;
    if (parDoigt || revoir()) return e.preventDefault();
    // Dans un champ déjà en cours de saisie, le menu du navigateur (orthographe, coller).
    if (champActif() && champAvant === e.target) return;
    const id = elementDe(e.target);
    if (!id && !isBackground(e.target)) return;
    e.preventDefault();
    quitterChamp();
    if (id && !choisis().includes(id)) select(id);
    setMenu({ x: e.clientX, y: e.clientY, gestes: id ? gestesDe(choisis()) : gestesDuFond(toWorld(e.clientX, e.clientY)) });
  };
  // ---- La ligne du temps et la palette (docs/reperes.md § 1 et 5) ---------------

  let monde!: HTMLDivElement;
  const ouvrirTemps = () => {
    reduire();
    // Un bouton garde le focus : il le retrouvera en fermant.
    if (champActif()) quitterChamp();
    select(null);
    setRevoir(true);
  };
  /** Rien à changer ici : lecture seule, ou le passé est à l'écran. */
  const fige = () => revoir() || sync.readOnly();
  const libreDe = (agir: () => void) => ({ si: () => !fige(), agir });
  const duChoix = (agir: () => void) => ({ si: () => !fige() && choisie(), agir });
  offrir({
    gestes: {
      note: libreDe(() => addNote()),
      carte: libreDe(addCarte),
      modele: libreDe(() => setBibliotheque(true)),
      sousCanevas: libreDe(addSubcanvas),
      cadre: libreDe(() => {
        const { x, y } = milieu();
        poserCadre({ x: x - VIDE.w / 2, y: y - VIDE.h / 2 });
      }),
      ajouter: libreDe(() => setAjout(true)),
      code: { si: () => !revoir() && !!livre("code"), agir: () => void voir(carteCode(st.elements, props.canvasId), livre("code")!) },
      terminal: { si: () => !revoir() && !!livre("terminal"), agir: () => void voir(carteTerminal(st.elements, props.canvasId), livre("terminal")!) },
      connaissances: { si: () => !revoir() && !!livre("connaissances"), agir: () => void chercher(livre("connaissances")!) },
      methodes: { si: () => !revoir() && !!livre("methodes"), agir: () => void voir(carteMethodes(st.elements, props.canvasId), livre("methodes")!) },
      // Une carte garde une recherche : la suivante a la sienne.
      recherche: { si: () => !fige() && !!livre("recherche"), agir: () => void voir(null, livre("recherche")!) },
      flux: { si: () => !revoir(), agir: () => void ouvrirFlux() },
      toutChoisir: { si: () => !revoir() && ids().length > 0, agir: () => choisir(visibles()) },
      dupliquer: duChoix(() => dupliquer(choisis())),
      grouper: { si: () => !fige() && libres(st.elements, choisis()).length > 0, agir: () => encadrer(choisis()) },
      ranger: { si: () => !fige() && choisis().length > 1, agir: () => void mettreEnRangs({ elements: choisis() }) },
      toutRanger: { si: () => !fige() && ids().length > 1, agir: () => void mettreEnRangs({ canevas: props.canvasId }) },
      supprimer: duChoix(() => supprimer(choisis())),
      toutVoir: { si: () => !revoir() && ids().length > 0, agir: () => setCam(ensemble()) },
      zoomerChoix: { si: () => !revoir() && choisie(), agir: () => zoomerSur(choisis()) },
      taille: centPourCent,
      demander: { si: () => !revoir() && choisie() && props.agents.length > 0, agir: () => props.onAsk(choisis()) },
      raccourcis: { si: () => !doigt(), agir: () => setAide(true) },
      garderVue: libreDe(() => setAGarder(true)),
      minicarte: { si: () => !revoir() && (deborde() || minicarteTenue()), agir: () => setMinicarte(!minicarte()) },
      liens: { si: () => !revoir(), agir: () => setTousLesLiens(!tousLesLiens()) },
      revoir: { si: () => !revoir(), agir: ouvrirTemps },
    },
    autres: () =>
      fige()
        ? []
        : (modeles.latest ?? []).map((m) => ({
            cle: `modele:${m.niveau}/${m.id}`,
            nom: tr("Poser : {nom}", { nom: m.nom }),
            icone: iconeModele(m),
            detail: tr("Modèle"),
            mots: m.description,
            agir: () => void poserModele(m).catch((e: Error) => setAvisDepot(e.message)),
          })),
  });

  const garder = () => garderVue(sync.projectId, props.canvasId, cam());
  onMount(() => {
    setPret(true);
    viewport.addEventListener("wheel", onWheel, { passive: false });
    viewport.addEventListener("molette-carte", surMoletteCarte);
    viewport.addEventListener("pointermove", finirGlisse, true);
    viewport.addEventListener("pointerdown", boutonDuMilieu, true);
    viewport.addEventListener("mousedown", sourisDuMilieu, true);
    viewport.addEventListener("mouseup", sourisDuMilieu, true);
    viewport.addEventListener("pointerdown", tenu, true);
    viewport.addEventListener("pointerdown", () => (champAvant = document.activeElement), true);
    window.addEventListener("pointerup", tenu, true);
    window.addEventListener("pointercancel", tenu, true);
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
    window.addEventListener("copy", onCopy);
    window.addEventListener("cut", onCopy);
    window.addEventListener("pagehide", garder);
    document.addEventListener("fullscreenchange", surPleinEcran);
  });
  onCleanup(() => {
    garder();
    clearTimeout(finGlisse);
    window.removeEventListener("pointerup", tenu, true);
    window.removeEventListener("pointercancel", tenu, true);
    window.removeEventListener("keydown", onKey);
    window.removeEventListener("paste", onPaste);
    window.removeEventListener("copy", onCopy);
    window.removeEventListener("cut", onCopy);
    window.removeEventListener("pagehide", garder);
    document.removeEventListener("fullscreenchange", surPleinEcran);
  });

  // ---- Rendu ----------------------------------------------------------------

  const demandable = () => (
    <button
      class="ask-agent"
      aria-label={tr("Demander à l'agent")}
      title={tr("Demander à l'agent")}
      disabled={!choisie()}
      onClick={() => props.onAsk(choisis())}
    >
      <Icone nom="agent" />
      <span class="long">{tr("Demander à l'agent")}</span>
      <span class="court">{tr("Demander")}</span>
    </button>
  );
  const Outil = (p: { nom: NomIcone; libelle: string; court?: string; action: () => void }) => (
    <button aria-label={`+ ${p.libelle}`} title={p.libelle} onClick={p.action}>
      <Icone nom={p.nom} />
      <span class="long">{p.libelle}</span>
      <span class="court">{p.court ?? p.libelle}</span>
    </button>
  );
  const Historique = () => (
    <div class="commandes" role="group" aria-label={tr("Historique")}>
      <button class="icon" aria-label={tr("Annuler||un geste")} title={avecTouches(tr("Annuler||un geste"), "annuler")} disabled={!sync.undo.canUndo()} onClick={() => sync.undo.undo()}>
        <Icone nom="annuler" />
      </button>
      <button class="icon" aria-label={tr("Rétablir")} title={avecTouches(tr("Rétablir"), "retablir")} disabled={!sync.undo.canRedo()} onClick={() => sync.undo.redo()}>
        <Icone nom="retablir" />
      </button>
    </div>
  );
  const observe = () => observationsDe(st.observations, { canvas: props.canvasId });

  return (
    <>
      <div class="canvas-area">
        <div class="canevas-barre">
          <Chemin sync={sync} canvasId={props.canvasId} onNavigate={props.onNavigate} />
          <Show when={observe().length > 0}>
            <Temoin
              nom="oeil"
              libelle={observe()
                .map(([, o]) => tr("Canevas {libelleObservation}", { libelleObservation: libelleObservation(o, props.agents) }))
                .join(", ")}
            />
          </Show>
          <Show when={reseauEffectif() === "all"}>
            <Temoin nom="reseau" libelle={tr("Réseau des cartes : libre")} />
          </Show>
          <Show when={!etroite()}>
            <Historique />
          </Show>
          <NotifierAgent sync={sync} agents={props.agents} />
          <MenuBouton icone="points" libelle={tr("Options du canevas")}>
            {(fermer) => (
              <>
                <Show when={!sync.readOnly()}>
                  <GesteMenu nom={tr("Ajouter au projet…")} fermer={fermer} agir={() => setAjout(true)} />
                </Show>
                <GesteMenu nom={tr("Revoir")} fermer={fermer} agir={ouvrirTemps} />
                <Show when={!doigt()}>
                  <button class="menu-ligne" onClick={() => (fermer(), setAide(true))}>{tr("Raccourcis clavier")}</button>
                </Show>
                <Show when={!sync.readOnly()}>
                  <GesteMenu nom={tr("Garder cette vue…")} fermer={fermer} agir={() => setAGarder(true)} />
                  <Show when={ids().length > 1}>
                    <GesteMenu nom={tr("Tout ranger")} fermer={fermer} agir={() => void mettreEnRangs({ canevas: props.canvasId })} />
                  </Show>
                </Show>
                <label class="menu-ligne">
                  <input type="checkbox" checked={tousLesLiens()} onChange={(e) => setTousLesLiens(e.currentTarget.checked)} />
                  {tr("Montrer tous les liens")}
                </label>
                <fieldset class="reseau-cartes">
                  <legend class="etiquette">{tr("Réseau des cartes")}</legend>
                  <For each={[{ valeur: "", libelle: tr("hérité") }, ...MODES_RESEAU_CARTES]}>
                    {(m) => (
                      <label class="menu-ligne">
                        <input
                          type="radio"
                          name="reseau-cartes"
                          checked={reseauDuCanevas() === m.valeur}
                          onChange={() => reglerReseau(m.valeur)}
                        />
                        {m.libelle}
                      </label>
                    )}
                  </For>
                </fieldset>
                <Show when={observe().length > 0}>
                  <div class="menu-observations">
                    <span class="etiquette">{tr("Observations")}</span>
                    <Observations
                      sync={sync}
                      cible={{ canvas: props.canvasId }}
                      agents={props.agents}
                      dire={(libelle) => tr("canevas {libelle}", { libelle })}
                    />
                  </div>
                </Show>
              </>
            )}
          </MenuBouton>
        </div>

        <div class="canevas-scene" onDragOver={onDragOver} onDragLeave={onDragLeave} onDrop={onDrop}>
          <div
            ref={viewport}
            class="viewport"
            classList={{ agrandi: !!agrandie(), survol: survol(), revoit: revoir() }}
            style={{
              "background-position": `${cam().x}px ${cam().y}px`,
              "background-size": `${24 * cam().z}px ${24 * cam().z}px`,
            }}
            onPointerDown={onPointerDown}
            onPointerMove={onPointerMove}
            onPointerUp={onPointerUp}
            onPointerCancel={onPointerUp}
            onDblClick={onDblClick}
            onClick={onClick}
            onContextMenu={onContextMenu}
            onScroll={surDefilement}
          >
            <span
              ref={avant}
              class="borne-clavier"
              tabindex={visibles().length > 0 && !agrandie() ? 0 : -1}
              onFocus={() => parcours.arriver(1)}
            />
            <div
              ref={monde}
              class="world"
              style={{
                transform: agrandie() ? "none" : `translate(${cam().x}px, ${cam().y}px) scale(${cam().z})`,
                // Au-dessus du dernier élément : les curseurs, un menu ouvert.
                "--devant": ids().length + 1,
              }}
            >
              <For each={ids()}>
                {(id) => untrack(() => estCadre(st.elements[id])) ? (
                  <Cadre
                    sync={sync}
                    id={id}
                    zoom={cam().z}
                    rang={rangs().get(id) ?? 0}
                    selected={choisis().includes(id)}
                    saisi={saisi() === id}
                    deplacable={deplacer() && selected() === id}
                    cible={cibles().includes(id)}
                    remote={selectionColor(id)}
                    auTravail={auTravail(id)}
                    autofocus={focusId() === id}
                    onSelect={(ajouter) => choisirUn(id, ajouter)}
                    onSeul={() => select(id)}
                    onZoomer={() => zoomerSur([id])}
                    groupe={choisis}
                    surCadres={setCibles}
                    gestes={() => gestesCadre(id)}
                  />
                ) : (
                  <Element
                    sync={sync}
                    id={id}
                    zoom={cam().z}
                    rang={rangs().get(id) ?? 0}
                    selected={choisis().includes(id)}
                    saisi={saisi() === id}
                    deplacable={deplacer() && selected() === id}
                    remote={selectionColor(id)}
                    autofocus={focusId() === id}
                    cachee={cachee(st.elements, id)}
                    auTravail={auTravail(id)}
                    surCadres={setCibles}
                    onSelect={(ajouter) => choisirUn(id, ajouter)}
                    onSeul={() => select(id)}
                    onZoomer={() => zoomerSur([id])}
                    groupe={choisis}
                    onSupprimer={() => supprimer([id])}
                    onEnter={props.onNavigate}
                    agents={props.agents}
                    onCode={() => setCodeDe(id)}
                    onReglages={() => setReglagesDe(id)}
                    modeles={modeles.latest ?? []}
                    agrandie={agrandie() === id}
                    onAgrandir={() => basculerAgrandie(id)}
                    onPleinEcran={() => pleinEcran(id)}
                    onEchap={reduire}
                    onAnnuler={(retablir) => (retablir ? sync.undo.redo() : sync.undo.undo())}
                  />
                )}
              </For>
              <Show when={!agrandie()}>
                <Liens
                  sync={sync}
                  canvasId={props.canvasId}
                  choisis={choisis()}
                  tous={tousLesLiens()}
                  zoom={cam().z}
                  vue={() => vue(cam())}
                  rang={cadres().length}
                  onAller={(id) => {
                    props.onNavigate(st.elements[id].canvas);
                    const la = montrable(st.elements, id);
                    choisir([la]);
                    amener(placeDe([la]));
                  }}
                  onEnTrop={setLiensEnTrop}
                />
              </Show>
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
            <span
              ref={apres}
              class="borne-clavier"
              tabindex={visibles().length > 0 && !agrandie() ? 0 : -1}
              onFocus={() => parcours.arriver(-1)}
            />
            <Show when={lasso()}>
              {(b) => (
                <div
                  class="lasso"
                  style={{
                    left: `${b().x * cam().z + cam().x}px`,
                    top: `${b().y * cam().z + cam().y}px`,
                    width: `${b().w * cam().z}px`,
                    height: `${b().h * cam().z}px`,
                  }}
                />
              )}
            </Show>
            <Show when={ids().length === 0}>
              <div class="empty-hint">
                <h2>{tr("Ce canevas est vide")}</h2>
                <div class="premiers-pas">
                  <PremierPas
                    nom="note"
                    titre={tr("Écrire une note")}
                    detail={tr("Une idée, une question")}
                    action={() => addNote()}
                  />
                  <PremierPas
                    nom="modele"
                    titre={tr("Choisir un modèle")}
                    detail={tr("Kanban, tableau, idées")}
                    action={() => setBibliotheque(true)}
                  />
                  <PremierPas
                    nom="carte"
                    titre={tr("Créer une carte")}
                    detail={tr("En HTML, CSS et JavaScript")}
                    action={addCarte}
                  />
                </div>
                <Show when={!doigt()}>
                  <p class="mono small">{tr("Double-clic : une note · Fichier déposé : une carte")}</p>
                </Show>
              </div>
            </Show>
          </div>
          <Show when={revoir()}>
            <LigneDuTemps
              sync={sync}
              canvasId={props.canvasId}
              archive={props.archive}
              monde={monde}
              onVoir={(l) => {
                const r = viewport.getBoundingClientRect();
                setCam(toutVoir(l, r.width, r.height - bas()));
              }}
              onRepris={setAvisGeste}
              onClose={() => setRevoir(false)}
            />
          </Show>
          <Show when={!agrandie() && !revoir()}>
            <div class="avis-canevas">
              {/* Au téléphone, les demandes sont déjà sous chaque vue. */}
              <Show when={!etroite()}>
                <AvisAccord sync={sync} agents={props.agents} onVoir={props.onVoirDemande} />
              </Show>
              <Show when={horsVue()}>
                <Avis texte={tr("Le contenu est hors de la vue.")}>
                  <button class="small" onClick={() => setCam(ensemble())}>{tr("Tout voir")}</button>
                </Avis>
              </Show>
              <Show when={agent()}>
                {(a) => (
                  <Avis texte={`${a().nom} : ${ditAgent(a().ecritures)}`} onFermer={() => setAgent(null)}>
                    <Show when={touchesAgent().length > 0}>
                      <button class="small" onClick={voirAgent}>{tr("Voir")}</button>
                    </Show>
                    <button class="small" onClick={annulerAgent}>{tr("Annuler||un geste")}</button>
                  </Avis>
                )}
              </Show>
              <Show when={avisGeste()}>
                {(t) => (
                  <Avis texte={t()} onFermer={() => setAvisGeste(null)}>
                    <button class="small" onClick={() => (setAvisGeste(null), sync.undo.undo())}>{tr("Annuler||un geste")}</button>
                  </Avis>
                )}
              </Show>
              <Show when={avisDit()}>{(t) => <Avis texte={t()} onFermer={() => setAvisDit(null)} />}</Show>
              <Show when={liensEnTrop() > 0}>
                <Avis texte={tr("{LIENS_MAX} liens sont montrés, {liensEnTrop} de plus ne le sont pas.", { LIENS_MAX, liensEnTrop: liensEnTrop() })} />
              </Show>
              <Show when={avisDepot()}>{(t) => <Avis erreur texte={t()} onFermer={() => setAvisDepot(null)} />}</Show>
            </div>
            {/* Flottante : la vue ne bouge pas quand elle paraît. */}
            <Show when={(etroite() || doigt()) && choisie()}>
              <div class="gestes-element" role="group" aria-label={tr("Élément choisi")}>
                <Show when={etroite()}>
                  <button onClick={() => props.onOuvrir(selected()!)}>
                    <Icone nom="agrandir" />
                    {tr("Ouvrir")}
                  </button>
                </Show>
                <button aria-pressed={deplacer()} onClick={() => setDeplacer((d) => !d)}>
                  <Icone nom="deplacer" />
                  {tr("Déplacer")}
                </button>
              </div>
            </Show>
            <Show when={minicarte() && (deborde() || minicarteTenue())}>
              <Minicarte
                elements={st.elements}
                ids={visibles()}
                vue={vue(cam())}
                onAller={(p) => {
                  const r = viewport.getBoundingClientRect();
                  setCam(centrer(cam(), p, r.width, r.height - bas()));
                }}
                onToutVoir={() => setCam(ensemble())}
                onTenir={setMinicarteTenue}
              />
            </Show>
            <div class="canevas-bas">
              <div class="dock" role="toolbar" aria-label={tr("Ajouter au canevas")}>
                <Outil nom="note" libelle={tr("Note")} action={() => addNote()} />
                <Outil nom="carte" libelle={tr("Carte")} action={addCarte} />
                <Outil nom="modele" libelle={tr("Modèle")} action={() => setBibliotheque(true)} />
                <Outil nom="sousCanevas" libelle={tr("Sous-canevas")} court={tr("Canevas")} action={addSubcanvas} />
                <Show when={livre("code")}>
                  {(m) => <Outil nom="code" libelle={tr("Code")} action={() => void voir(carteCode(st.elements, props.canvasId), m())} />}
                </Show>
                <Show when={livre("connaissances")}>
                  {(m) => <Outil nom="recherche" libelle={tr("Chercher")} court={tr("Trouver")} action={() => void chercher(m())} />}
                </Show>
                <Outil nom="flux" libelle={tr("Flux")} action={ouvrirFlux} />
                {demandable()}
              </div>
              <Show when={etroite()}>
                <Historique />
              </Show>
              <div class="commandes zoom" role="group" aria-label={tr("Vue")}>
                <Show when={!etroite()}>
                  <button
                    class="icon"
                    aria-label={tr("Minicarte")}
                    title={deborde() ? tr("Minicarte") : tr("Minicarte : tout est déjà à l'écran")}
                    aria-pressed={minicarte()}
                    disabled={!deborde() && !minicarteTenue()}
                    onClick={() => setMinicarte(!minicarte())}
                  >
                    <Icone nom="minicarte" />
                  </button>
                </Show>
                <button
                  class="icon"
                  aria-label={tr("Réduire la vue")}
                  title={tr("Réduire la vue")}
                  onClick={() => zoomerAuCentre(1 / 1.25)}
                >
                  <Icone nom="moins" />
                </button>
                <button
                  class="zoom-taux mono"
                  aria-label={tr("Revenir à 100 %")}
                  title={avecTouches(tr("Revenir à 100 %"), "taille")}
                  onClick={centPourCent}
                >
                  {Math.round(cam().z * 100)} %
                </button>
                <button
                  class="icon"
                  aria-label={tr("Agrandir la vue")}
                  title={tr("Agrandir la vue")}
                  onClick={() => zoomerAuCentre(1.25)}
                >
                  <Icone nom="plus" />
                </button>
                <button class="icon" aria-label={tr("Tout voir")} title={avecTouches(tr("Tout voir"), "toutVoir")} onClick={() => setCam(ensemble())}>
                  <Icone nom="plein" />
                </button>
              </div>
            </div>
          </Show>
        </div>
      </div>
      <Show when={menu()} keyed>
        {(m) => <MenuCanevas {...m} onClose={() => setMenu(null)} />}
      </Show>
      <Show when={ajout()}>
        <AjouterAuProjet sync={sync} onAjoute={montrerAjout} onAgents={props.onAgents} onErreur={setAvisDepot} onClose={() => setAjout(false)} />
      </Show>
      <Show when={aGarder()}>
        <GarderVue
          onGarder={(nom) => sync.edit((d) => garderSignet(d, nom, props.canvasId, vue()), tr("vue gardée"))}
          onClose={() => setAGarder(false)}
        />
      </Show>
      <Show when={aide()}>
        <Raccourcis onClose={() => setAide(false)} />
      </Show>
      <Show when={bibliotheque()}>
        <Bibliotheque
          projet={sync.projectId}
          modeles={modeles.latest ?? []}
          onPoser={(m) => poserModele(m, () => setBibliotheque(false))}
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
    </>
  );
}

/** Ce que la barre signale du canevas ; « Options du canevas » permet d'y agir. */
const Temoin = (props: { nom: NomIcone; libelle: string }) => (
  <span class="temoin" role="img" aria-label={props.libelle} title={props.libelle}>
    <Icone nom={props.nom} taille={16} />
  </span>
);

const PremierPas = (props: { nom: NomIcone; titre: string; detail: string; action: () => void }) => (
  <button onClick={props.action}>
    <Icone nom={props.nom} taille={20} />
    <strong>{props.titre}</strong>
    <span class="muted small">{props.detail}</span>
  </button>
);

/** Une ligne en haut du canevas : ce qui vient de se passer, et quoi en faire. */
function Avis(props: { texte: string; erreur?: boolean; onFermer?: () => void; children?: JSX.Element }) {
  return (
    <p class="avis small" classList={{ error: props.erreur }} role={props.erreur ? "alert" : "status"}>
      <span>{props.texte}</span>
      {props.children}
      <Show when={props.onFermer}>
        <button class="icon" aria-label={tr("Fermer")} onClick={() => props.onFermer?.()}>
          <Icone nom="fermer" taille={14} />
        </button>
      </Show>
    </p>
  );
}

function Element(props: {
  sync: ProjectSync;
  id: string;
  zoom: number;
  /** Sa place du fond au devant. */
  rang: number;
  selected: boolean;
  /** Tenu par un doigt. */
  saisi: boolean;
  /** « Déplacer » est allumé : le coin qui redimensionne se montre au doigt. */
  deplacable: boolean;
  remote?: { id: string; name: string };
  /** Dans un cadre plié : vivante, sans s'afficher. */
  cachee: boolean;
  auTravail: AgentNomme[];
  /** Les cadres où tomberait ce qu'on tient. */
  surCadres: (cadres: string[]) => void;
  autofocus: boolean;
  /** Le choisir ; `ajouter` (Maj) : avec les autres, ou plus. */
  onSelect: (ajouter: boolean) => void;
  /** Le choisir, lui seul. */
  onSeul: () => void;
  /** Remplir la vue avec lui. */
  onZoomer: () => void;
  /** Tous les éléments choisis. */
  groupe: () => string[];
  onSupprimer: () => void;
  onEnter: (canvas: string) => void;
  agents: ProjectAgent[];
  onCode: () => void;
  onReglages: () => void;
  modeles: ModeleInfo[];
  agrandie: boolean;
  onAgrandir: () => void;
  onPleinEcran: () => void;
  onEchap: () => void;
  onAnnuler: (retablir: boolean) => void;
}) {
  const { sync } = props;
  const el = () => sync.state.elements[props.id];
  const setText = (v: string) => sync.edit((d) => S.childText(d, "elements", props.id, "text").update(v), undefined, props.id);

  const drag = (e: PointerEvent & { currentTarget: HTMLElement }, mode: "move" | "resize") => {
    // Une carte agrandie ne se déplace ni ne se redimensionne.
    if (props.agrandie) return;
    glisser(e, {
      choisir: props.onSelect,
      seul: props.onSeul,
      tenir: () => tenir(sync, mode === "move" ? props.groupe() : [props.id], mode, () => props.zoom, props.surCadres),
    });
  };

  // Une note qu'on vient de poser reçoit le focus pour qu'on y écrive tout de suite.
  // Le nom d'un sous-canevas neuf aussi, prêt à être remplacé.
  let champ: HTMLTextAreaElement | HTMLInputElement | undefined;
  createEffect(() => {
    if (!props.autofocus) return;
    // Sans attendre l'image suivante : les premières lettres tapées iraient au canevas.
    champ?.focus({ preventScroll: true });
    if (el()?.kind === "portal") champ?.select();
  });

  const inside = () => (el()?.target ? S.contenuDe(sync.state, el().target!) : 0);
  // Au doigt, des cibles de 44 px ne tiennent pas dans un en-tête à l'échelle du canevas.
  const repliees = () => !props.agrandie && (doigt() || el().w < CARTE_ETROITE);
  const EnTete = (p: { children: JSX.Element }) => (
    <div
      class="handle"
      onPointerDown={(e) => drag(e, "move")}
      onDblClick={(e) => {
        // De près, le double-clic choisit un mot du titre ; de loin, le titre ne se lit plus.
        const garde = props.zoom < TITRE_LISIBLE ? "button, .menu-volet" : "input, button, .menu-volet";
        if (props.agrandie || (e.target as Element).closest(garde)) return;
        (document.activeElement as HTMLElement | null)?.blur();
        if (el().target) props.onEnter(el().target!);
        else props.onZoomer();
      }}
    >
      <Icone nom={iconeDe(el())} taille={16} />
      <Show when={el().kind === "carte"} fallback={<span class="etiquette">{TYPES[el().kind] ?? TYPES.note}</span>}>
        <input
          class="carte-titre"
          aria-label={tr("Titre de la carte")}
          title={el().text}
          placeholder={tr("Sans titre")}
          value={el().text}
          onInput={(e) => setText(e.currentTarget.value)}
        />
      </Show>
      {p.children}
    </div>
  );
  /** Ce que les deux sortes de cartes ont en commun. */
  const communs = {
    entete: (actions: JSX.Element) => <EnTete>{actions}</EnTete>,
    onSupprimer: props.onSupprimer,
  };

  return (
    <Show when={el()}>
      <div
        class={`element ${el().kind}`}
        data-id={props.id}
        role="group"
        aria-label={nommer(sync.state.elements, props.id)}
        tabindex="-1"
        classList={{
          cachee: props.cachee,
          selected: props.selected,
          agrandie: props.agrandie,
          saisi: props.saisi,
          deplacable: props.deplacable,
        }}
        // Agrandie, la carte garde sa place dans le canevas mais en occupe tout le cadre.
        style={
          props.agrandie
            ? { "--remote": "transparent", "z-index": 1 }
            : {
                transform: `translate(${el().x}px, ${el().y}px)`,
                width: `${el().w}px`,
                height: `${el().h}px`,
                "--rang": props.rang,
                "--remote": props.remote ? actorColor(props.remote.id) : "transparent",
              }
        }
        onPointerDown={(e) => {
          e.stopPropagation();
          if (e.pointerType !== "touch" && e.button === 0) props.onSelect(e.shiftKey);
        }}
        // Maj+clic choisit : il ne place pas le curseur dans le texte.
        onMouseDown={(e) => {
          if (!e.shiftKey || (e.target as Element).contains(document.activeElement)) return;
          e.preventDefault();
          (document.activeElement as HTMLElement | null)?.blur();
        }}
      >
        <Marques remote={props.remote} agents={props.auTravail} />
        <Observations sync={sync} cible={{ element: props.id }} agents={props.agents} dire={(libelle) => libelle} />
        <Show
          when={el().kind !== "carte"}
          fallback={
            <Show
              when={!apercuDe(el())}
              fallback={
                <ApercuVue
                  {...communs}
                  repliees={repliees()}
                  sync={sync}
                  id={props.id}
                  agents={props.agents}
                  onReglages={props.onReglages}
                  agrandie={props.agrandie}
                  onAgrandir={props.onAgrandir}
                  onPleinEcran={props.onPleinEcran}
                />
              }
            >
              <Show
                when={!estHublot(el())}
                fallback={
                  <CarteHublot
                    {...communs}
                    repliees={repliees()}
                    sync={sync}
                    id={props.id}
                    agents={props.agents}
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
                    {...communs}
                    repliees={repliees()}
                    sync={sync}
                    agents={props.agents}
                    onReglages={props.onReglages}
                    agrandie={props.agrandie}
                    onAgrandir={props.onAgrandir}
                    onPleinEcran={props.onPleinEcran}
                  />
                }
              >
              <Show
                when={!estQualite(el())}
                fallback={
                  <QualiteVue
                    {...communs}
                    repliees={repliees()}
                    sync={sync}
                    agrandie={props.agrandie}
                    onAgrandir={props.onAgrandir}
                    onPleinEcran={props.onPleinEcran}
                  />
                }
              >
              <Show
                when={!estCode(el())}
                fallback={
                  <CodeVue
                    {...communs}
                    repliees={repliees()}
                    sync={sync}
                    id={props.id}
                    agents={props.agents}
                    onReglages={props.onReglages}
                    agrandie={props.agrandie}
                    onAgrandir={props.onAgrandir}
                    onPleinEcran={props.onPleinEcran}
                  />
                }
              >
              <Show
                when={!estFichier(el())}
                fallback={
                  <FichierVue
                    {...communs}
                    repliees={repliees()}
                    sync={sync}
                    id={props.id}
                    agents={props.agents}
                    onReglages={props.onReglages}
                    agrandie={props.agrandie}
                    onAgrandir={props.onAgrandir}
                    onPleinEcran={props.onPleinEcran}
                  />
                }
              >
              <Show
                when={!estMethodes(el())}
                fallback={
                  <MethodesVue
                    {...communs}
                    repliees={repliees()}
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
                when={!estRecherche(el())}
                fallback={
                  <RechercheVue
                    {...communs}
                    repliees={repliees()}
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
                when={!estConnaissances(el())}
                fallback={
                  <ConnaissancesVue
                    {...communs}
                    repliees={repliees()}
                    sync={sync}
                    id={props.id}
                    agents={props.agents}
                    onReglages={props.onReglages}
                    agrandie={props.agrandie}
                    onAgrandir={props.onAgrandir}
                    onPleinEcran={props.onPleinEcran}
                  />
                }
              >
                <Show
                  when={!estTerminal(el())}
                  fallback={
                    <CarteTerminal
                      {...communs}
                      repliees={repliees()}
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
                  when={!estEquipe(el())}
                  fallback={
                    <EquipeVue
                      {...communs}
                      repliees={repliees()}
                      sync={sync}
                      id={props.id}
                      agents={props.agents}
                      agrandie={props.agrandie}
                      onAgrandir={props.onAgrandir}
                      onPleinEcran={props.onPleinEcran}
                    />
                  }
                >
                <Show
                  when={!estTournoi(el())}
                  fallback={
                    <TournoiVue
                      {...communs}
                      repliees={repliees()}
                      sync={sync}
                      id={props.id}
                      agents={props.agents}
                      agrandie={props.agrandie}
                      onAgrandir={props.onAgrandir}
                      onPleinEcran={props.onPleinEcran}
                    />
                  }
                >
                <Show
                  when={!estCarteImage(el())}
                  fallback={
                    <ImageVue
                      {...communs}
                      repliees={repliees()}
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
                  when={!estCroquis(el())}
                  fallback={
                    <CroquisVue
                      {...communs}
                      repliees={repliees()}
                      sync={sync}
                      id={props.id}
                      agents={props.agents}
                      onReglages={props.onReglages}
                      agrandie={props.agrandie}
                      onAgrandir={props.onAgrandir}
                      onPleinEcran={props.onPleinEcran}
                    />
                  }
                >
                <Show
                  when={!estDesFlux(el())}
                  fallback={
                    <CarteDesFlux
                      {...communs}
                      repliees={repliees()}
                      sync={sync}
                      id={props.id}
                      agents={props.agents}
                      agrandie={props.agrandie}
                      onAgrandir={props.onAgrandir}
                      onPleinEcran={props.onPleinEcran}
                    />
                  }
                >
                  <CarteVue
                    {...communs}
                    repliees={repliees()}
                    sync={sync}
                    id={props.id}
                    onCode={props.onCode}
                    onReglages={props.onReglages}
                    modeles={props.modeles}
                    agrandie={props.agrandie}
                    onAgrandir={props.onAgrandir}
                    onPleinEcran={props.onPleinEcran}
                    onEchap={props.onEchap}
                    onAnnuler={props.onAnnuler}
                  />
              </Show>
              </Show>
              </Show>
              </Show>
              </Show>
              </Show>
                </Show>
                </Show>
                </Show>
                </Show>
                </Show>
              </Show>
              </Show>
              </Show>
            </Show>
          }
        >
          <EnTete>
            <ActionsCarte onSupprimer={props.onSupprimer} />
          </EnTete>
          <Show
            when={el().kind === "portal"}
            fallback={
              <textarea
                ref={(e) => (champ = e)}
                value={el().text}
                placeholder={tr("Écris une idée, une question, une hypothèse…")}
                onInput={(e) => setText(e.currentTarget.value)}
                // Relue, une note longue se montre par son début.
                onBlur={(e) => (e.currentTarget.scrollTop = 0)}
              />
            }
          >
            <div class="portal-body">
              <input
                ref={(e) => (champ = e)}
                aria-label={tr("Nom du sous-canevas")}
                placeholder={tr("Sans nom")}
                value={el().text}
                onInput={(e) => {
                  const v = e.currentTarget.value;
                  const t = el().target;
                  sync.edit((d) => {
                    S.childText(d, "elements", props.id, "text").update(v);
                    if (t) S.renameCanvas(d, t, v);
                  }, undefined, props.id);
                }}
              />
              <span class="portal-pied">
                <span class="muted small mono">{trn(inside(), "{n} élément", "{n} éléments")}</span>
                <button onClick={() => el().target && props.onEnter(el().target!)}>
                  {tr("Entrer")}
                  <Icone nom="chevron" taille={14} />
                </button>
              </span>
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
  agents: ProjectAgent[];
  dire: (libelle: string) => string;
}) {
  const liste = () => observationsDe(props.sync.state.observations, props.cible);
  return (
    <Show when={liste().length > 0}>
      <div class="observed-tags">
        <For each={liste()}>
          {([id, o]) => {
            const libelle = () => props.dire(libelleObservation(o, props.agents));
            return (
              <span class="observed-tag">
                {libelle()}
                <button
                  class="icon"
                  aria-label={tr("Retirer l'observation : {libelle}", { libelle: libelle() })}
                  title={tr("Retirer l'observation")}
                  onClick={() => props.sync.edit((d) => S.removeObservation(d, id), tr("observation retirée"))}
                >
                  <Icone nom="fermer" taille={12} />
                </button>
              </span>
            );
          }}
        </For>
      </div>
    </Show>
  );
}
