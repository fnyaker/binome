import { For, Show, createEffect, createMemo, createResource, createSignal, on, onCleanup, onMount, untrack } from "solid-js";

import { offrir } from "../actions";
import { contextFromSelection, ContextItem, FIL, cleInstance } from "../chat";
import { ProjectInfo, actorColor, api, localActor } from "../api";
import { travailEnCours } from "../cartes/travail";
import { nommerActeurs } from "../couleurs";
import { corpsDuProjet } from "../heritage";
import { region, tr, trn } from "../langues/langue";
import { titreOnglet } from "../onglet";
import { garderLieu, lieuGarde } from "../vues";
import { VUES, type Vue, lireAppareil } from "../appareil";
import { creerCouches } from "../couche";
import { retours } from "../retours";
import { etroite } from "../ecran";
import { actionDe, regles } from "../raccourcis";
import { clavierLibre, ecrit } from "../saisie";
import * as S from "../schema";
import { addAgent, agentRole, choiceName } from "../settings";
import { OUVRIR_PLUGINS, carteOuverte } from "../plugins";
import { carteCode, PROJET_CHANGE, PROJET_REGLE, nomDe } from "../code";
import { carteEquipe } from "../equipe";
import { carteConnaissances } from "../connaissances";
import { type MontrerFichier, carteFichier, endroitDe } from "../fichier";
import { liaisonDe } from "../liaisonCode";
import { autour, placeLibre } from "../place";
import { regrouper } from "../quand";
import { cleLieu, entreesReglages, lieuxDuProjet, noterEndroit } from "../palette";
import { RUBRIQUES_PROJET } from "../rubriques";
import { ProjectSync } from "../sync";
import { pressee } from "../touches";
import { type AvisAttendu, apercuDe, avisAttendus } from "../apercu";
import { placeLibre as placeAuBord } from "../captures";
import { estCarteFlux, listerFlux } from "../flux/modele";
import { vouloirFlux } from "../flux/voulu";
import { type Ou, cible, relireCentre, setCible } from "../nouvelles";
import { appelee, setAppelee } from "../micro";
import { type Avis, attentesFlux, avisNouveaux, creerGuet, nouveaux, prevenir } from "../notifications";
import { ListeFils, NouveauFil, creerFils } from "./Fils";
import { aJoindre, setAJoindre } from "../partageRecu";
import Icone from "./Icone";
import Modal from "./Modal";
import JournalAudit from "./JournalAudit";
import MonNom from "./MonNom";
import SansInternet from "./SansInternet";
import { Cloche, FenetreNouvelles, Retour, allerVoir } from "./Nouvelles";
import CartesTelephone from "./CartesTelephone";
import ChatPanel, { AvisCard, PermissionCard } from "./ChatPanel";
import { ContexteDialog, JaugeContexte } from "./ContexteAgent";
import { roleDe } from "../roles";
import { BoutonPause, RepriseAgent } from "./RepriseAgent";
import Canvas from "./Canvas";
import AttentesFlux from "./flux/Attentes";
import DocEditor from "./DocEditor";
import { BoutonPalette, reglagesApplication } from "./Palette";
import ProjectSettingsDialog from "./ProjectSettingsDialog";
import SettingsDialog from "./SettingsDialog";
import Signets from "./Signets";
import { definirAccents } from "../theme/accent";

/** En dessous, la conversation s'ouvre à la demande : le canevas garde sa place. */
const FIL_OUVERT = 1000;
/** Les fenêtres de l'application ; « resume » : les notifications, au résumé du projet. */
type Fenetre = "settings" | "project" | "audit" | "avis" | "resume";
/** À partir d'ici, un document a sa colonne à côté du canevas (projet.css). */
const QUATRE_COLONNES = 1440;

export default function ProjectView(props: { projectId: string; onLeave: () => void }) {
  const sync = new ProjectSync(props.projectId, localActor());
  onCleanup(() => sync.close());
  const st = sync.state;

  // Le projet se rouvre là où on l'a laissé ; un canevas ou un document disparu
  // entre-temps ramène au canevas principal (currentCanvas, currentDoc).
  const lieu = lieuGarde(props.projectId);
  const [canvas, poserCanvas] = createSignal(lieu.canevas ?? S.ROOT_CANVAS);
  /** Quitter le canevas ferme ses cartes : si l'une garde un travail pas
   * enregistré, l'humain confirme. */
  const [aQuitter, setAQuitter] = createSignal<(() => void) | null>(null);
  const quitter = (agir: () => void) => void (travailEnCours() ? setAQuitter(() => agir) : agir());
  const setCanvas = (id: string) => (id === canvas() ? undefined : quitter(() => poserCanvas(id)));
  const [openDoc, setOpenDoc] = createSignal(lieu.doc);
  createEffect(() => garderLieu(props.projectId, { canevas: canvas(), doc: openDoc() }));
  // Un partage ou le raccourci « Dicter » arrive dans le fil.
  const versLeFil = appelee() !== null || aJoindre()?.projet === props.projectId;
  onCleanup(() => setAppelee(null));
  const [chatOpen, setChatOpen] = createSignal(versLeFil || innerWidth > FIL_OUVERT);

  // Sur téléphone (docs/telephone.md) : une vue à la fois, et ce qui s'ouvre
  // par-dessus se ferme par le bouton retour du navigateur.
  const [vue, setVue] = createSignal<Vue>(versLeFil ? "fil" : lireAppareil().vue);
  const couches = creerCouches(window, retours.quandCalme);
  onCleanup(couches.arreter);
  /** L'id de ce qui est ouvert de cette sorte, sur téléphone. */
  const ouvert = (sorte: "carte" | "doc") => {
    const c = couches.courante();
    return etroite() && c?.sorte === sorte ? c.id! : null;
  };
  const panneau = () => etroite() && couches.courante()?.sorte === "panneau";
  const allerA = (v: Vue) => {
    couches.fermer();
    setVue(v);
  };
  const filVisible = () => (etroite() ? vue() === "fil" && !currentDoc() : chatOpen());
  const fils = creerFils(sync, filVisible);
  const nonLus = fils.enTout;
  /** Un fil choisi dans la barre latérale se montre. */
  const montrerFil = () => (etroite() ? allerA("fil") : setChatOpen(true));
  const [nouveauFil, setNouveauFil] = createSignal(false);
  const ouvrirNouveauFil = () => (panneau() ? couches.fermer(() => setNouveauFil(true)) : setNouveauFil(true));
  let fermerPanneau: HTMLButtonElement | undefined;
  createEffect(() => panneau() && fermerPanneau?.focus());

  // Sélection du canevas, partagée avec « Demander à l'agent ».
  const [selected, setSelected] = createSignal<string | null>(null);
  const [attach, setAttach] = createSignal<{ n: number; items: ContextItem[]; images?: File[]; texte?: string } | null>(null);
  const ask = (ids: string[]) => {
    const items = contextFromSelection(st, ids);
    if (items.length === 0) return;
    setChatOpen(true);
    setVue("fil");
    setAttach((a) => ({ n: (a?.n ?? 0) + 1, items }));
  };
  /** Le réglage que montrent les réglages en s'ouvrant. */
  const [aMontrer, setAMontrer] = createSignal<string>();
  const [dialog, setDialog] = createSignal<Fenetre | null>(null);
  const fermerFenetre = () => (setDialog(null), setAMontrer(undefined));
  /** Une fenêtre ouverte depuis le panneau du téléphone prend sa place. */
  const ouvrirFenetre = (d: Fenetre) => {
    if (panneau()) couches.fermer(() => setDialog(d));
    else setDialog(d);
  };
  // L'agent dont on regarde le contexte.
  const [contexteDe, setContexteDe] = createSignal<{ id: string; name: string; fil: string } | null>(null);
  /** Le contexte montré d'un agent : celui du fil affiché s'il y travaille. */
  const filDeLAgent = (id: string) => (fils.fil()?.members.includes(id) ? fils.courant() : FIL);
  const [info, { mutate: setInfo, refetch: relireInfo }] = createResource(async () =>
    (await api.listProjects()).find((p) => p.id === props.projectId),
  );
  // Un réglage du projet gardé hors de sa fenêtre (l'auteur des commits).
  const relireProjet = () => void relireInfo();
  window.addEventListener(PROJET_CHANGE, relireProjet);
  onCleanup(() => window.removeEventListener(PROJET_CHANGE, relireProjet));
  // Une carte dont le plugin manque mène à ceux du projet.
  const versPlugins = () => {
    // pas-un-texte : la rubrique, par son nom
    setAMontrer("Plugins");
    ouvrirFenetre("project");
  };
  window.addEventListener(OUVRIR_PLUGINS, versPlugins);
  onCleanup(() => window.removeEventListener(OUVRIR_PLUGINS, versPlugins));
  // Liste d'agents poussée par le moteur (un flux ajoute ou retire les siens).
  // Chacune une seule fois : une ancienne n'efface pas ce qui a changé depuis.
  const poussee = createMemo(() => sync.chat().roster);
  createEffect(() => {
    const roster = poussee();
    if (roster) setInfo((p) => (p ? { ...p, agents: roster } : p));
  });
  // Les avis que des agents attendent, et de quoi aller les donner.
  const avis = createMemo(() => avisAttendus(sync.executions(), st.elements), [], {
    // Un changement ailleurs sur le canevas ne redessine pas la demande.
    equals: (a, b) => JSON.stringify(a) === JSON.stringify(b),
  });
  // Les cartes Code et Fichier : le fil et les cartes y ouvrent des fichiers.
  /** Pose un modèle livré, ou d'un plugin, à côté de la carte `pres` ou de tout le reste. */
  const poserModele = async (
    id: string,
    reglages: { parametres?: Record<string, unknown>; titre?: string } = {},
    pres?: string,
    niveau: "livre" | "plugin" = "livre",
  ) => {
    const m = (await api.modeles.lister(props.projectId)).find((m) => m.niveau === niveau && m.id === id);
    if (!m) throw new Error(niveau === "livre" ? tr("Ce moteur n'a pas la carte « {id} ».", { id }) : tr("La carte « {id} » n'est pas là : son plugin est éteint, ou ne l'a plus dans cette version.", { id }));
    const voisine = pres ? st.elements[pres] : undefined;
    const canevas = voisine?.canvas ?? currentCanvas();
    const boites = Object.values(st.elements).filter((e) => e.canvas === canevas);
    const taille = { w: m.largeur, h: m.hauteur };
    const zone = boites.length > 0 ? autour(boites) : { x: 0, y: 0, ...taille };
    const cote = voisine ?? zone;
    const place = placeLibre(boites, { x: cote.x + cote.w, y: cote.y, ...taille }, zone);
    const { elements } = await api.modeles.poser(props.projectId, m, { canevas, ...place, ...reglages });
    await sync.pose(elements);
    return elements[0];
  };
  const [echecOuvrir, setEchecOuvrir] = createSignal<{ titre: string; texte: string } | null>(null);
  let derniere = Promise.resolve();
  /** Une carte à la fois : une demande faite pendant une pose attend son tour,
   * et trouve alors la carte au lieu d'en poser une seconde. */
  const aSonTour = (f: () => Promise<void>) => (derniere = derniere.then(f));
  /** Montre une carte, trouvée ou posée par `trouver`, puis fait `ensuite`. */
  const ouvrirCarte = (trouver: () => string | null | Promise<string>, ensuite?: (id: string) => void) =>
    aSonTour(async () => {
      try {
        const id = (await trouver())!;
        setCanvas(st.elements[id].canvas);
        ensuite?.(id);
        noterEndroit(cleLieu(props.projectId, "carte", id));
        if (etroite()) {
          setVue("cartes");
          if (ouvert("carte") !== id) couches.ouvrir({ sorte: "carte", id });
        } else setVise((v) => ({ n: (v?.n ?? 0) + 1, id }));
      } catch (e) {
        setEchecOuvrir({ titre: tr("Le fichier ne s'ouvre pas"), texte: (e as Error).message });
      }
    });
  let equipeDemandee = false;
  /** La carte Équipe : elle s'ouvre, ou se pose d'abord. */
  const ouvrirEquipe = async () => {
    if (equipeDemandee) return;
    equipeDemandee = true;
    await aSonTour(async () => {
      try {
        const id = carteEquipe(st.elements, currentCanvas()) ?? (await poserModele("equipe"));
        const ouvrir = () => voirApercu({ canevas: st.elements[id].canvas, carte: id });
        if (panneau()) couches.fermer(ouvrir);
        else ouvrir();
      } catch (e) {
        setEchecOuvrir({ titre: tr("La carte Équipe ne s'ouvre pas"), texte: (e as Error).message });
      }
    });
    equipeDemandee = false;
  };
  const joindre = (items: ContextItem[], images: File[] = [], texte?: string) => {
    if (etroite()) allerA("fil");
    setChatOpen(true);
    setAttach((a) => ({ n: (a?.n ?? 0) + 1, items, images, texte }));
  };
  // Ce qu'une autre application a partagé vers ce projet.
  createEffect(() => {
    const p = aJoindre();
    if (p?.projet !== props.projectId || !sync.ready() || !info()) return;
    setAJoindre(null);
    untrack(() => joindre([], p.fichiers, p.texte));
  });
  /** La carte de ce modèle livré qui montre déjà ce fichier. */
  const carteModele = (id: string, chemin: string) =>
    Object.keys(st.elements).find((c) => {
      const { modele, parametres } = st.elements[c];
      return modele?.id === id && modele.niveau === "livre" && parametres?.fichier === chemin;
    });
  /** Un message à montrer dans la conversation ; `n` change à chaque demande. */
  const [messageVise, setMessageVise] = createSignal<{ n: number; id: string } | null>(null);
  const liaison = liaisonDe(sync);
  liaison.brancher({
    ouvrir: (chemin, lignes) =>
      void ouvrirCarte(
        () => carteCode(st.elements, currentCanvas()) ?? poserModele("code"),
        (id) => liaison.montrer(id, chemin, lignes),
      ),
    enCarte: (chemin, endroit) =>
      void ouvrirCarte(
        () => carteFichier(st.elements, currentCanvas(), chemin) ?? poserModele("fichier", { parametres: { chemin }, titre: nomDe(chemin) }),
        (id) => endroit && liaison.montrerFichier(id, endroit),
      ),
    aller: (c) => {
      if (c.t === "document") return void ouvrirDoc(c.id);
      if (c.t === "message") {
        if (etroite()) allerA("fil");
        setChatOpen(true);
        return void setMessageVise((m) => ({ n: (m?.n ?? 0) + 1, id: c.id }));
      }
      if (c.t === "memoire" || c.t === "conversation")
        return void ouvrirCarte(
          () => carteConnaissances(st.elements, currentCanvas()) ?? poserModele("connaissances"),
          (carte) => (c.t === "conversation" ? liaison.montrerConversation({ carte, id: c.id, message: c.message }) : liaison.montrerNote({ carte, id: c.id })),
        );
      // Sur téléphone, un sous-canevas s'ouvre en liste : sa tuile n'a rien à montrer.
      const dedans = etroite() && st.elements[c.id]?.target;
      if (!dedans) return void ouvrirCarte(() => c.id);
      setCanvas(dedans);
      allerA("cartes");
    },
    modele: (id, chemin, pres) =>
      ouvrirCarte(() => carteModele(id, chemin) ?? poserModele(id, { parametres: { fichier: chemin }, titre: nomDe(chemin) }, pres)),
    avecPlugin: (avec, chemin, pres) =>
      ouvrirCarte(
        () =>
          carteOuverte(st.elements, st.elements[pres].canvas, avec, chemin) ??
          poserModele(avec.modele, { parametres: { [avec.parametre]: chemin }, titre: nomDe(chemin) }, pres, "plugin"),
      ),
    citer: (item, images) => joindre([item], images),
    parler: () => joindre([]),
    sansHistorique: () => (info()?.codeHistory ?? reglages()?.codeHistory) === 0,
    enCopie: () =>
      (info()?.agents ?? []).some((a) => a.workspace === "copy") || (info()?.workspace ?? reglages()?.workspace) === "copy",
    regler: (reglage) => {
      setAMontrer(reglage);
      setDialog("project");
    },
    reglerApplication: (reglage) => montrerReglage("settings")(reglage),
    archive: () => !!info()?.archived,
  });
  // Un agent montre un fichier : on y va, sauf si l'humain écrit.
  let derniereTouche = 0;
  const noterTouche = () => (derniereTouche = Date.now());
  onMount(() => window.addEventListener("keydown", noterTouche, true));
  onCleanup(() => window.removeEventListener("keydown", noterTouche, true));
  const [fichierEnAttente, setFichierEnAttente] = createSignal<MontrerFichier | null>(null);
  const allerMontrer = (m: MontrerFichier) => {
    setFichierEnAttente(null);
    void ouvrirCarte(
      () => m.carte,
      () => liaison.montrerFichier(m.carte, endroitDe(m)),
    );
  };
  const recevoirMontrer = (m: MontrerFichier, essais: number) => {
    if (!st.elements[m.carte]) {
      // Posée à l'instant, la carte peut arriver après l'annonce ; supprimée, jamais.
      if (essais > 0) setTimeout(() => recevoirMontrer(m, essais - 1), 250);
    } else if (ecrit(derniereTouche, Date.now())) setFichierEnAttente(m);
    else allerMontrer(m);
  };
  onCleanup(sync.surMontrer((m) => recevoirMontrer(m, 8)));
  const [vise, setVise] = createSignal<{ n: number; id: string } | null>(null);
  const voirApercu = (a: Pick<AvisAttendu, "canevas" | "carte">) => {
    setCanvas(a.canevas);
    if (etroite()) {
      setVue("cartes");
      couches.ouvrir({ sorte: "carte", id: a.carte });
    } else setVise((v) => ({ n: (v?.n ?? 0) + 1, id: a.carte }));
  };
  const voirCarte = (carte: string) => voirApercu({ canevas: st.elements[carte].canvas, carte });
  /** Ouvre un flux dans la carte Flux ; il n'y en a pas : elle se pose d'abord. */
  const voirFlux = async (flux: string) => {
    const cartes = Object.entries(st.elements).filter(([, e]) => estCarteFlux(e));
    let carte = (cartes.find(([, e]) => e.canvas === currentCanvas()) ?? cartes[0])?.[0];
    try {
      if (!carte) {
        const m = { niveau: "livre", id: "flux" };
        const { elements } = await api.modeles.poser(props.projectId, m, placeAuBord(Object.values(st.elements), currentCanvas()));
        await sync.pose(elements);
        carte = elements[0];
      }
      vouloirFlux(flux);
      voirApercu({ canevas: st.elements[carte].canvas, carte });
    } catch (e) {
      console.error("la carte Flux ne s'ouvre pas", e);
    }
  };
  const attentes = createMemo(() => attentesFlux(sync.flux(), listerFlux(st)), [], {
    equals: (a, b) => JSON.stringify(a) === JSON.stringify(b),
  });
  let attentesVues: Avis[] = [];
  createEffect(() => {
    for (const a of nouveaux(attentesVues, attentes())) signaler(a);
    attentesVues = attentes();
  });
  /** La carte Flux ouverte les montre déjà. */
  const fluxAilleurs = () => attentes().length > 0 && !(ouvert("carte") && estCarteFlux(st.elements[ouvert("carte")!] ?? {}));
  /** Sur téléphone, sauf ceux de la carte ouverte. */
  const avisAilleurs = () => avis().filter((a) => a.carte !== ouvert("carte"));
  // Les agents attendent l'humain (autorisation, avis), ou ont fini, pendant qu'il
  // regarde ailleurs : une notification du système, s'il les a allumées.
  const signaler = (a: Avis) => {
    const regardee = document.visibilityState === "visible" && document.hasFocus();
    void prevenir(a, untrack(info)?.name ?? tr("Binome"), regardee);
  };
  const guet = creerGuet(signaler);
  onCleanup(guet.arreter);
  createEffect(() => guet.voir(sync.chat(), untrack(info)?.agents ?? []));
  let avisVus: AvisAttendu[] = [];
  createEffect(() => {
    for (const a of avisNouveaux(avisVus, avis())) signaler(a);
    avisVus = avis();
  });
  /** Là où mène une ligne des notifications. */
  const allerNouvelle = ({ t, id }: Ou) => {
    if (t === "message") return liaison.aller({ t, id });
    if (t === "reglage") return montrerReglage("settings")(id);
    if (t === "agent") return void ouvrirEquipe();
    if (t === "flux") return void voirFlux(id);
    if (t === "code") return void ouvrirCarte(() => carteCode(st.elements, currentCanvas()) ?? poserModele("code"));
    if (t === "apercu") {
      const montre = Object.keys(st.elements).find((c) => apercuDe(st.elements[c]) === id);
      return void ouvrirCarte(() => montre ?? poserModele("apercu", { parametres: { recette: id } }));
    }
    if (!st.elements[id]) return void setEchecOuvrir({ titre: tr("Cette carte n'est plus là"), texte: tr("Elle a été supprimée depuis.") });
    liaison.aller({ t, id });
  };
  createEffect(() => {
    const c = cible();
    if (!sync.ready() || c?.projet !== props.projectId) return;
    setCible(null);
    untrack(() => allerNouvelle(c.ou));
  });
  // La cloche suit tout de suite ce que le projet ouvert attend.
  createEffect(
    on(
      () => sync.chat().permissions.length + avis().length + attentes().length,
      () => {
        const bientot = setTimeout(() => void relireCentre(api.notifications, () => props.projectId), 500);
        onCleanup(() => clearTimeout(bientot));
      },
      { defer: true },
    ),
  );
  // Le titre de l'onglet : le projet, et combien de choses attendent.
  createEffect(() => {
    const aVoir = nonLus() + sync.chat().permissions.length + avis().length + attentes().length;
    document.title = titreOnglet(st.meta.name, aVoir);
  });
  onCleanup(() => (document.title = tr("Binome")));
  createEffect(() =>
    nommerActeurs([...(info()?.agents ?? []).map((a) => a.id), sync.actor.id, ...Object.values(sync.peers()).map((p) => p.actor.id)]),
  );
  onCleanup(() => nommerActeurs([]));
  // L'accent propre du projet remplace celui de l'application tant qu'il est ouvert.
  createEffect(() => definirAccents({ projet: info()?.accent ?? null }));
  onCleanup(() => definirAccents({ projet: null }));
  const [discovery] = createResource(api.harnesses);
  // Le réseau des cartes des canevas qui ne le règlent pas : projet, sinon application.
  const [reglages, { refetch: relireReglages }] = createResource(() => api.settings().catch(() => null));
  const reseauDefaut = () => info()?.cardNetwork ?? reglages()?.cardNetwork ?? "ask";
  const harnessOf = (id: string) => discovery()?.harnesses.find((h) => h.id === id);
  /** Pourquoi un harness ne répond pas : dit sur la ligne de ses agents. */
  const harnessEnPanne = (id: string) => {
    if (!discovery() || discovery()!.scanning) return null;
    const h = harnessOf(id);
    if (!h) return tr("Harness introuvable sur ce PC");
    return h.status.state === "failed" ? tr("Injoignable : {message}", { message: h.status.message }) : null;
  };
  /** Un projet sans agent en reçoit un d'un clic, depuis le fil. */
  const harnessPrets = () =>
    (discovery()?.harnesses ?? []).filter((h) => h.status.state === "ready" && (reglages()?.harnesses[h.id]?.enabled ?? true));
  const ajouterAgent = async (harness: string) => {
    const agents = addAgent(info()!.agents, harness, reglages()!);
    setInfo(await api.projectSettings(props.projectId, corpsDuProjet(info()!, agents)));
  };
  const harnessName = (id: string) => harnessOf(id)?.name ?? id;

  // Si le canevas ou le document affiché disparaît (suppression distante), on revient en lieu sûr.
  const currentCanvas = createMemo(() => (st.canvases[canvas()] ? canvas() : S.ROOT_CANVAS));
  const currentDoc = createMemo(() => {
    const id = etroite() ? ouvert("doc") : openDoc();
    return id && st.documents[id] ? id : null;
  });

  const ouvrirDoc = (id: string) => (etroite() ? couches.ouvrir({ sorte: "doc", id }) : setOpenDoc(id));
  const fermerDoc = () => (etroite() ? couches.fermer() : setOpenDoc(null));
  /** Un canevas choisi dans la barre latérale. */
  const choisirCanevas = (id: string) => {
    setCanvas(id);
    if (etroite()) allerA(vue() === "fil" ? "cartes" : vue());
  };

  /** Un signet à montrer, jusqu'à ce que le canevas y soit. */
  const [signet, setSignet] = createSignal<string | null>(null);
  const allerAuSignet = (id: string) => {
    setCanvas(st.signets![id].canevas);
    setSignet(id);
    if (etroite()) allerA("canevas");
  };

  const sections = createMemo(() =>
    Object.entries(st.sections).sort(([, a], [, b]) => a.order - b.order),
  );
  const docsOf = (section: string) =>
    Object.entries(st.documents)
      .filter(([, d]) => d.section === section)
      .sort(([, a], [, b]) => a.order - b.order);

  const addSection = () => {
    sync.edit((d) => S.createSection(d, tr("Nouvelle section"), Date.now()), tr("nouvelle section"));
  };
  /** Une section ou un sous-canevas à supprimer avec ce qu'il contient : ce
   * contenu ne se voit pas d'ici, l'humain confirme. Vide, il part aussitôt. */
  const [aSupprimer, setASupprimer] = createSignal<{ titre: string; quoi: string; agir: () => void } | null>(null);
  const supprimer = (titre: string, nom: string, n: number, compte: string, agir: () => void) =>
    n === 0 ? agir() : setASupprimer({ titre, quoi: tr("« {nom} » · {compte}", { nom: nom || tr("Sans nom"), compte }), agir });
  const removeSection = (id: string, name: string) =>
    supprimer(tr("Supprimer la section ?"), name, docsOf(id).length, trn(docsOf(id).length, "{n} document", "{n} documents"), () =>
      sync.edit((d) => S.deleteSection(d, id), tr("suppression de la section {name}", { name })),
    );
  const removeCanvas = (id: string, name: string) =>
    supprimer(tr("Supprimer le sous-canevas ?"), name, S.contenuDe(st, id), trn(S.contenuDe(st, id), "{n} élément", "{n} éléments"), () => {
      if (S.canvasPath(st, currentCanvas()).includes(id)) setCanvas(S.ROOT_CANVAS);
      sync.edit((d) => S.deleteCanvas(d, id), tr("suppression du sous-canevas {name}", { name }));
    });
  const addDocument = (section: string) => {
    let id = "";
    sync.edit((d) => (id = S.createDocument(d, section, tr("Sans titre"))), tr("nouveau document"));
    ouvrirDoc(id);
  };

  // Annuler / rétablir : seulement les changements de cet acteur, pas ceux des autres.
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape" && panneau()) return couches.fermer();
    // Un champ annule sa propre frappe ; une fenêtre cache ce qui changerait.
    if (!clavierLibre()) return;
    const a = actionDe(e, regles());
    // Libérées par un autre réglage, elles feraient annuler au navigateur la
    // dernière frappe d'un champ qu'on a quitté.
    if (!a && pressee(e, ["Ctrl+Z", "Ctrl+Maj+Z", "Ctrl+Y"])) e.preventDefault();
    if (a !== "annuler" && a !== "retablir") return;
    e.preventDefault();
    if (a === "annuler") sync.undo.undo();
    else sync.undo.redo();
  };
  onMount(() => window.addEventListener("keydown", onKey));
  onCleanup(() => window.removeEventListener("keydown", onKey));

  // ---- Ce que propose la palette (docs/reperes.md § 1) -------------------------

  noterEndroit(`projet:${props.projectId}`);
  createEffect(() => sync.ready() && noterEndroit(cleLieu(props.projectId, "canevas", currentCanvas())));
  createEffect(() => currentDoc() && noterEndroit(cleLieu(props.projectId, "document", currentDoc()!)));
  /** Sans la place des quatre colonnes, un document cache le canevas où l'on va. */
  const degager = () => !etroite() && innerWidth < QUATRE_COLONNES && setOpenDoc(null);
  const montrerReglage = (fenetre: "settings" | "project") => (nom: string) => {
    setAMontrer(nom);
    ouvrirFenetre(fenetre);
  };
  /** La ligne du temps cache le présent : rien ne s'y change. */
  const enRevue = () => !!document.querySelector(".temps");
  offrir({
    projet: sync,
    gestes: {
      annuler: { si: () => sync.undo.canUndo() && !enRevue(), agir: () => void sync.undo.undo() },
      retablir: { si: () => sync.undo.canRedo() && !enRevue(), agir: () => void sync.undo.redo() },
      reglages: () => ouvrirFenetre("settings"),
      reglagesProjet: { si: () => !!info(), agir: () => ouvrirFenetre("project") },
      audit: () => ouvrirFenetre("audit"),
      nouvelles: () => ouvrirFenetre("avis"),
      projets: () => quitter(props.onLeave),
      equipe: { si: () => !enRevue(), agir: () => void ouvrirEquipe() },
      document: { si: () => sync.ready() && !sync.readOnly() && sections().length > 0, agir: () => addDocument(sections()[0][0]) },
      ecrire: { si: () => !info()?.archived, agir: () => joindre([]) },
    },
    autres: () => [
      ...(info() ? entreesReglages("projet", tr("Réglages du projet"), RUBRIQUES_PROJET, montrerReglage("project")) : []),
      ...reglagesApplication(montrerReglage("settings")),
    ],
    lieux: () =>
      lieuxDuProjet(
        props.projectId,
        st,
        { canevas: currentCanvas(), doc: currentDoc() },
        {
          canevas: (id) => (degager(), choisirCanevas(id)),
          carte: (id) => (degager(), liaison.aller({ t: "carte", id })),
          document: ouvrirDoc,
          signet: (id) => (degager(), allerAuSignet(id)),
        },
      ),
  });

  // Journal : qui a changé quoi, rafraîchi régulièrement.
  const [journal, { refetch }] = createResource(() => api.journal(props.projectId, 12));
  const timer = window.setInterval(refetch, 4000);
  onCleanup(() => window.clearInterval(timer));

  const CanvasTree = (p: { parent: string; depth: number }) => (
    <For each={S.sousCanevas(st, p.parent)}>
      {([id, c]) => (
        <>
          <li>
            <button
              class="link"
              classList={{ active: currentCanvas() === id }}
              style={{ "padding-left": `calc(var(--space-8) + ${p.depth} * var(--space-12))` }}
              onClick={() => choisirCanevas(id)}
            >
              {c.name || tr("Sans nom")}
            </button>
            <button class="icon hover-only" title={c.name ? tr("Supprimer {nom}", { nom: c.name }) : tr("Supprimer ce sous-canevas")} onClick={() => removeCanvas(id, c.name)}>
              <Icone nom="fermer" taille={14} />
            </button>
          </li>
          <CanvasTree parent={id} depth={p.depth + 1} />
        </>
      )}
    </For>
  );

  return (
    <div
      class="project"
      classList={{ "with-doc": !!currentDoc(), "sans-fil": !chatOpen() }}
    >
      <Show when={etroite() && !ouvert("carte")}>
        <header class="barre-haut">
          <button
            class="icon"
            aria-label={tr("Ouvrir le panneau du projet")}
            aria-expanded={panneau()}
            onClick={() => couches.ouvrir({ sorte: "panneau" })}
          >
            <Icone nom="menu" taille={22} />
          </button>
          <span class="barre-nom">{st.meta.name}</span>
          <Show when={sync.status() !== "online"}>
            <span class={`status ${sync.status()}`} role="status">
              {sync.status() === "connecting" ? tr("Connexion…") : tr("Hors ligne")}
            </span>
          </Show>
          <SansInternet court />
          <Cloche onOuvrir={() => ouvrirFenetre("avis")} />
          <BoutonPalette court />
        </header>
      </Show>
      <Show when={panneau()}>
        <div class="voile-panneau" onClick={() => couches.fermer()} />
      </Show>
      <aside class="sidebar" classList={{ ouverte: panneau() }}>
        <header class="cote-tete">
          <div class="cote-haut">
            <button class="ghost back" aria-label={tr("← Projets")} onClick={() => quitter(props.onLeave)}>
              <Icone nom="retour" />
              {tr("Projets")}
            </button>
            <Show
              when={etroite()}
              fallback={
                <>
                  <SansInternet />
                  <Cloche onOuvrir={() => ouvrirFenetre("avis")} />
                </>
              }
            >
              <button ref={fermerPanneau} class="icon fermer-panneau" aria-label={tr("Fermer le panneau")} onClick={() => couches.fermer()}>
                <Icone nom="fermer" />
              </button>
            </Show>
          </div>
          <Show when={!etroite()}>
            <BoutonPalette />
          </Show>
          <input
            class="project-name"
            aria-label={tr("Nom du projet")}
            value={st.meta.name}
            onChange={(e) => sync.edit((d) => S.renameProject(d, e.currentTarget.value), tr("projet renommé"))}
          />
          <div class={`status ${sync.status()}`} role="status">
            {
              {
                online: tr("Synchronisé"),
                connecting: tr("Connexion…"),
                offline: tr("Hors ligne, reconnexion…"),
                closed: tr("Fermé : {valeur}", { valeur: sync.closedReason() ?? "" }),
              }[sync.status()]
            }
          </div>
        </header>

        <div class="cote-corps">
          <h3>
            {tr("Fils||de discussion")}
            <button class="icon" title={tr("Nouveau fil")} aria-label={tr("Nouveau fil")} disabled={!info()?.agents.length} onClick={ouvrirNouveauFil}>
              <Icone nom="plus" taille={16} />
            </button>
          </h3>
          <ListeFils fils={fils} sync={sync} agents={info()?.agents ?? []} onChoisir={montrerFil} />

          <h3>{tr("Canevas")}</h3>
          <ul class="tree">
            <li>
              <button
                class="link"
                classList={{ active: currentCanvas() === S.ROOT_CANVAS }}
                aria-current={currentCanvas() === S.ROOT_CANVAS ? "page" : undefined}
                onClick={() => choisirCanevas(S.ROOT_CANVAS)}
              >
                {st.canvases[S.ROOT_CANVAS]?.name ?? tr("Canevas principal")}
              </button>
            </li>
            <CanvasTree parent={S.ROOT_CANVAS} depth={1} />
          </ul>

          <Signets sync={sync} onAller={allerAuSignet} />

          <h3>
            {tr("Documents")}
            <button class="icon" title={tr("Nouvelle section")} aria-label={tr("Nouvelle section")} onClick={addSection}>
              <Icone nom="plus" taille={16} />
            </button>
          </h3>
          <For each={sections()} fallback={<p class="muted small cote-vide">{tr("Aucune section")}</p>}>
            {([sid, s]) => (
              <div class="section">
                <div class="section-head">
                  <input
                    class="inline"
                    aria-label={tr("Nom de la section")}
                    value={s.name}
                    onChange={(e) => sync.edit((d) => S.renameSection(d, sid, e.currentTarget.value), tr("section renommée"))}
                  />
                  <button class="icon" title={tr("Nouveau document")} aria-label={tr("Nouveau document dans {name}", { name: s.name })} onClick={() => addDocument(sid)}>
                    <Icone nom="plus" taille={16} />
                  </button>
                  <button class="icon hover-only" title={tr("Supprimer la section {name}", { name: s.name })} onClick={() => removeSection(sid, s.name)}>
                    <Icone nom="fermer" taille={14} />
                  </button>
                </div>
                <ul>
                  <For each={docsOf(sid)}>
                    {([did, d]) => (
                      <li>
                        <button
                          class="link"
                          classList={{ active: currentDoc() === did }}
                          aria-current={currentDoc() === did ? "page" : undefined}
                          onClick={() => ouvrirDoc(did)}
                        >
                          {d.title || tr("Sans titre")}
                        </button>
                      </li>
                    )}
                  </For>
                </ul>
              </div>
            )}
          </For>

          <h3>
            {tr("Agents")}
            <button
              class="icon"
              title={tr("Réglages du projet")}
              aria-label={tr("Réglages du projet")}
              onClick={() => ouvrirFenetre("project")}
              disabled={!info()}
            >
              <Icone nom="reglages" taille={16} />
            </button>
          </h3>
          <ul class="project-agents">
            <For each={info()?.agents ?? []} fallback={<li class="muted small cote-vide">{info() ? tr("Aucun agent") : tr("Chargement…")}</li>}>
              {(a, i) => (
                <li>
                  <span class="agent-ligne">
                    <span class="dot agent" aria-hidden="true" style={{ background: actorColor(a.id) }} />
                    <span class="agent-name">{a.name}</span>
                    <BoutonPause projectId={sync.projectId} agentId={a.id} nom={a.name} pause={!!sync.chat().pauses[a.id]} />
                  </span>
                  <span class="muted small">
                    <Show when={agentRole(info()?.agents ?? [], a)}>
                      {(role) => <><span class="subagent">{role()}</span> · </>}
                    </Show>
                    {[
                      roleDe(reglages()?.roles ?? [], a.role)?.name,
                      harnessName(a.harness),
                      choiceName(harnessOf(a.harness), "model", a.model),
                      choiceName(harnessOf(a.harness), "thought_level", a.effort),
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                    {i() === 0 ? ` ${tr("(par défaut)")}` : ""}
                  </span>
                  <Show when={harnessEnPanne(a.harness)}>
                    {(cause) => <span class="error small">{cause()}</span>}
                  </Show>
                  <RepriseAgent projectId={sync.projectId} agentId={a.id} nom={a.name} chat={sync.chat()} sansBouton />
                  <JaugeContexte
                    agentId={a.id}
                    name={a.name}
                    context={sync.chat().contexts[cleInstance(a.id, filDeLAgent(a.id))]}
                    etat={sync.chat().agents[cleInstance(a.id, filDeLAgent(a.id))]?.state}
                    onOpen={() => {
                      const ouvrir = () => setContexteDe({ id: a.id, name: a.name, fil: filDeLAgent(a.id) });
                      if (panneau()) couches.fermer(ouvrir);
                      else ouvrir();
                    }}
                  />
                </li>
              )}
            </For>
          </ul>
          <button class="equipe-ouvrir petit" onClick={() => void ouvrirEquipe()}>
            <Icone nom="equipe" taille={15} />
            {tr("Équipe et coûts")}
          </button>

          <h3>{tr("Présents")}</h3>
          <ul class="peers">
            <MonNom sync={sync} />
            <For each={Object.values(sync.peers())}>
              {(p) => (
                <li>
                  <span class="dot" style={{ background: actorColor(p.actor.id) }} />
                  {p.actor.name}
                  <Show when={p.state?.canvas && st.canvases[p.state.canvas!]}>
                    <span class="muted small"> · {st.canvases[p.state!.canvas!].name}</span>
                  </Show>
                </li>
              )}
            </For>
          </ul>

          <details class="journal">
            <summary>
              {tr("Modifications")}
              <Icone nom="chevron" />
            </summary>
            <ul>
              <For each={regrouper(journal.latest ?? [])}>
                {(e) => (
                  <li>
                    <span class="dot" style={{ background: actorColor(e.actorId) }} />
                    <span class="journal-quoi">
                      <strong>{e.actorName}</strong> {e.summary}
                      {e.fois > 1 ? ` ${tr("({n} fois)", { n: e.fois })}` : ""}
                    </span>
                    <time class="muted mono" datetime={e.at}>
                      {new Date(e.at).toLocaleTimeString(region(), { hour: "2-digit", minute: "2-digit" })}
                    </time>
                  </li>
                )}
              </For>
            </ul>
          </details>
        </div>

        <nav class="cote-pied" aria-label={tr("Application")}>
          <button class="link" onClick={() => ouvrirFenetre("settings")}>
            <Icone nom="reglages" />
            {tr("Réglages")}
          </button>
          <button class="link" onClick={() => ouvrirFenetre("audit")}>
            <Icone nom="journal" />
            {tr("Journal d'audit")}
          </button>
        </nav>
      </aside>

      <Show when={!etroite() || (vue() !== "fil" && !currentDoc())}>
        <Show when={sync.ready()} fallback={<div class="loading">{tr("Chargement du projet…")}</div>}>
          <Show
            when={etroite() && vue() === "cartes"}
            fallback={
              <Canvas
                sync={sync}
                canvasId={currentCanvas()}
                onNavigate={setCanvas}
                selected={selected()}
                onSelect={setSelected}
                onAsk={ask}
                onVoirDemande={(p) => {
                  setChatOpen(true);
                  setMessageVise((m) => ({ n: (m?.n ?? 0) + 1, id: p.messageId }));
                }}
                viser={vise()}
                signet={signet()}
                onSignet={() => setSignet(null)}
                archive={!!info()?.archived}
                agents={info()?.agents ?? []}
                reseauDefaut={reseauDefaut()}
                onAgents={() => void relireInfo()}
                onOuvrir={(id) => {
                  setVue("cartes");
                  couches.ouvrir({ sorte: "carte", id });
                }}
              />
            }
          >
            <CartesTelephone
              sync={sync}
              canvasId={currentCanvas()}
              onNavigate={setCanvas}
              ouverte={ouvert("carte")}
              onOuvrir={(id) => couches.ouvrir({ sorte: "carte", id })}
              onFermer={() => couches.fermer()}
              agents={info()?.agents ?? []}
            />
          </Show>
        </Show>
      </Show>

      <Show when={dialog() === "settings"}>
        <SettingsDialog montrer={aMontrer()} onClose={() => (fermerFenetre(), void relireReglages())} />
      </Show>
      <Show when={dialog() === "project" && info()}>
        <ProjectSettingsDialog
          project={info() as ProjectInfo}
          onSaved={(p) => {
            setInfo(p);
            window.dispatchEvent(new Event(PROJET_REGLE));
          }}
          montrer={aMontrer()}
          onClose={fermerFenetre}
        />
      </Show>
      <Show when={aQuitter()} keyed>
        {(agir) => (
          <Modal
            title={tr("Quitter sans enregistrer ?")}
            onClose={() => setAQuitter(null)}
            pied={
              <>
                <button autofocus onClick={() => setAQuitter(null)}>
                  {tr("Rester")}
                </button>
                <button class="danger" onClick={() => (setAQuitter(null), agir())}>
                  {tr("Quitter")}
                </button>
              </>
            }
          >
            <p>{tr("Une carte de ce canevas a des changements pas encore enregistrés : ils seront perdus.")}</p>
          </Modal>
        )}
      </Show>
      <Show when={aSupprimer()} keyed>
        {(s) => (
          <Modal
            title={s.titre}
            onClose={() => setASupprimer(null)}
            pied={
              <>
                <button autofocus onClick={() => setASupprimer(null)}>{tr("Annuler")}</button>
                <button class="danger" onClick={() => (setASupprimer(null), s.agir())}>{tr("Supprimer")}</button>
              </>
            }
          >
            <p class="doc-suppression">{s.quoi}</p>
          </Modal>
        )}
      </Show>
      <Show when={echecOuvrir()} keyed>
        {(echec) => (
          <Modal
            title={echec.titre}
            onClose={() => setEchecOuvrir(null)}
            pied={
              <button autofocus onClick={() => setEchecOuvrir(null)}>{tr("Fermer")}</button>
            }
          >
            <p class="doc-suppression">{echec.texte}</p>
          </Modal>
        )}
      </Show>
      <Show when={fichierEnAttente()}>
        {(m) => (
          <p class="avis avis-montrer" role="status">
            <span>{tr("Un agent te montre {nomDe}.", { nomDe: nomDe(m().chemin) })}</span>
            <button class="small" onClick={() => allerMontrer(m())}>{tr("Voir")}</button>
            <button class="icon" aria-label={tr("Fermer l'avis")} onClick={() => setFichierEnAttente(null)}>
              <Icone nom="fermer" taille={14} />
            </button>
          </p>
        )}
      </Show>
      <Show when={nouveauFil() && info()}>
        <NouveauFil
          fils={fils}
          agents={info()!.agents}
          roles={reglages()?.roles ?? []}
          harness={discovery.error ? [] : (discovery()?.harnesses ?? [])}
          onOuvert={montrerFil}
          onFermer={() => setNouveauFil(false)}
        />
      </Show>
      <Show when={contexteDe()} keyed>
        {(c) => (
          <ContexteDialog
            projectId={props.projectId}
            agentId={c.id}
            name={c.name}
            fil={c.fil}
            sync={sync}
            onClose={() => setContexteDe(null)}
          />
        )}
      </Show>
      <Show when={dialog() === "avis" || dialog() === "resume"}>
        <FenetreNouvelles
          projet={props.projectId}
          vue={dialog() as "avis" | "resume"}
          onAller={(projet, ou) => (setDialog(null), ou.t === "reglage" ? allerNouvelle(ou) : allerVoir(projet, ou))}
          onClose={() => setDialog(null)}
        />
      </Show>
      <Retour projet={props.projectId} onVoir={() => ouvrirFenetre("resume")} />
      <Show when={dialog() === "audit"}>
        <JournalAudit projectId={props.projectId} agents={info()?.agents ?? []} onClose={() => setDialog(null)} />
      </Show>
      <Show when={sync.readOnly()}>
        <div class="closed-banner" role="note">{tr("Lecture seule : ce projet vient d'une version plus récente de Binome. Mets Binome à jour pour le modifier.")}</div>
      </Show>
      <Show when={sync.status() === "closed"}>
        <div class="closed-banner">
          {tr("Ce projet n'est plus disponible ({closedReason}).", { closedReason: sync.closedReason() })}
          <button class="link" onClick={props.onLeave}>{tr("Retour aux projets")}</button>
        </div>
      </Show>

      <Show when={currentDoc()} keyed>
        {(id) => <DocEditor sync={sync} docId={id} onClose={fermerDoc} />}
      </Show>

      <ChatPanel
        sync={sync}
        agents={info()?.agents ?? []}
        open={filVisible()}
        attach={attach()}
        viser={messageVise()}
        avis={avis()}
        onVoirApercu={voirApercu}
        onVoirCarte={voirCarte}
        attentesFlux={attentes().length}
        onVoirFlux={voirFlux}
        onToggle={() => (etroite() ? allerA("fil") : setChatOpen((o) => !o))}
        fils={fils}
        roles={reglages()?.roles ?? []}
        onNouveauFil={() => setNouveauFil(true)}
        onOpenSettings={() => setDialog("project")}
        harness={info() && reglages() ? harnessPrets() : []}
        onAjouterAgent={ajouterAgent}
        archived={!!info()?.archived}
        canevas={currentCanvas()}
      />

      {/* Au pouce : les demandes d'autorisation, puis les vues, quelle que soit la vue. */}
      <Show when={etroite()}>
        <Show when={sync.chat().permissions.length > 0 || avisAilleurs().length > 0 || fluxAilleurs()}>
          <div class="approbations" role="region" aria-label={tr("Approbations en attente")}>
            <Show when={fluxAilleurs()}>
              <AttentesFlux sync={sync} onVoir={voirFlux} onVoirApercu={voirCarte} />
            </Show>
            <For each={avisAilleurs()}>{(a) => <AvisCard avis={a} onVoir={() => voirApercu(a)} />}</For>
            <For each={sync.chat().permissions}>{(p) => <PermissionCard permission={p} sync={sync} />}</For>
          </div>
        </Show>
        <Show when={!ouvert("carte")}>
          <div class="barre-vues" role="tablist" aria-label={tr("Vues du projet")}>
            <For each={VUES}>
              {(v) => (
                <button role="tab" aria-selected={vue() === v.valeur} onClick={() => allerA(v.valeur)}>
                  {v.libelle}
                  <Show when={v.valeur === "fil" && nonLus() > 0}>
                    <span class="badge" aria-label={tr("{nonLus} non lus", { nonLus: nonLus() })}>{nonLus()}</span>
                  </Show>
                </button>
              )}
            </For>
          </div>
        </Show>
      </Show>
    </div>
  );
}
