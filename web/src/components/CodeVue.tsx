// La carte Code (docs/code.md) : les fichiers du projet, ce que chacun y a
// changé, et Git. À gauche trois onglets, à droite ce qu'on a choisi ; étroite,
// la carte montre l'un puis l'autre. Rien de ce que l'humain écrit ne se perd :
// voir brouillons.ts.

import { type JSX, Match, Show, Switch, createEffect, createMemo, createSignal, on, onCleanup, onMount } from "solid-js";
import { Portal } from "solid-js/web";

import { carteApi } from "../api";
import { brouillonsDe } from "../brouillons";
import {
  type Entree,
  type EtatGit,
  type EvenementCode,
  type Fichier,
  SUJET_FICHIER,
  aSuivre,
  cheminSaisi,
  dossierDe,
  dossiersVers,
  fichierDemande,
  fichierOuvert,
  joindre,
  nomDe,
} from "../code";
import { type CodeApi, codeApi, dejaPris, introuvable } from "../codeApi";
import { type Plage, garderVueCode, liaisonDe, vueCodeGardee } from "../liaisonCode";
import { nombreARelire } from "../copies";
import { type Reserve, suivreReserves } from "../reserves";
import type { AgentNomme } from "../notifier";
import type { ProjectSync } from "../sync";
import ActionsCarte from "./ActionsCarte";
import { AvisCarte, creerAvis, retenirMolette, retenirTouche } from "./avisCarte";
import CodeChangements from "./CodeChangements";
import CodeCopies, { type SuiviCopies, suivreCopies } from "./CodeCopies";
import CodeDifference, { type SourceDiff } from "./CodeDifference";
import CodeFichier from "./CodeFichier";
import CodeFichiers from "./CodeFichiers";
import CodeGit from "./CodeGit";
import CodeGithub, { type SuiviGithub, suivreGithub } from "./CodeGithub";
import CodeJournal from "./CodeJournal";
import Icone, { type NomIcone } from "./Icone";
import { GesteMenu } from "./MenuBouton";
import Modal from "./Modal";
import "../code.css";
import { tr } from "../langues/langue";

/** En deçà, la liste et le contenu ne tiennent plus côte à côte. */
const ETROITE_PX = 600;
/** L'humain vient de toucher la carte : « Suivre » n'y change rien pendant ce temps. */
const MAINS_MS = 15_000;
/** Ce que l'humain vient d'enregistrer n'est pas l'œuvre d'un agent. */
const A_MOI_MS = 4000;
/** Un agent finit son tour juste avant que ses derniers fichiers s'annoncent. */
const TRAINE_MS = 5000;

type Onglet = "fichiers" | "changements" | "copies" | "git" | "github";
const ONGLETS: { id: Onglet; libelle: string; icone: NomIcone }[] = [
  { id: "fichiers", libelle: tr("Fichiers"), icone: "dossier" },
  { id: "changements", libelle: tr("Changements"), icone: "historique" },
  { id: "copies", libelle: tr("Copies"), icone: "reunion" },
  { id: "git", libelle: tr("Git"), icone: "branche" },
  { id: "github", libelle: tr("GitHub"), icone: "bifurcation" },
];

type Contenu =
  | { t: "fichier"; chemin: string; viser?: { n: number; lignes?: Plage } }
  | { t: "diff"; chemin: string; source: SourceDiff }
  /** La fin du journal d'un test ; `chemin` : son nom. */
  | { t: "journal"; chemin: string; id: number; lire: () => Promise<string> };

/** Un nom à taper : un fichier neuf, ou un nouveau nom. */
type Saisie = { t: "creer"; depart: string } | { t: "renommer"; depart: string; dossier?: boolean };

/** Ce qu'il faut pour lire, modifier et comparer un fichier : la carte Fichier
 * (docs/fichier.md) reprend ces morceaux. */
export interface ContexteEdition {
  sync: ProjectSync;
  api: CodeApi;
  brouillons: ReturnType<typeof brouillonsDe>;
  agents: () => AgentNomme[];
  /** Projet en lecture seule. */
  seule: () => boolean;
  etroit: () => boolean;
  ouvrirFichier: (chemin: string, lignes?: Plage) => void;
  ouvrirDiff: (chemin: string, source: SourceDiff) => void;
  /** Étroite : revenir à la liste. */
  fermerContenu: () => void;
  /** Les fichiers déjà lus, et de quoi relire. */
  disque: (chemin: string) => Fichier | undefined;
  relire: (chemin: string) => Promise<Fichier>;
  poserDisque: (f: Fichier) => void;
  /** Une ligne en haut de la carte : ce qui vient de se passer. */
  dire: (texte: string, geste?: { libelle: string; agir: () => void }) => void;
  echouer: (e: unknown) => void;
  /** Ce fichier vient d'être enregistré par l'humain. */
  aMoi: (chemin: string) => void;
  /** Les versions qui ont touché ce fichier, dans la carte Code. */
  voirChangements?: (chemin: string) => void;
  /** Les gestes sur le fichier qui sont propres à la carte. */
  menu: (chemin: string, fermer: () => void) => JSX.Element;
  /** La carte Fichier met l'éditeur dans son propre cadre. */
  habit?: {
    tete: (p: { detail?: JSX.Element; children: JSX.Element }) => JSX.Element;
    corps: (p: {
      editeur: () => JSX.Element;
      texte: () => string;
      onChoix: (p: Plage | null) => void;
      /** Ce qui se fait des lignes choisies. */
      pied: () => JSX.Element;
    }) => JSX.Element;
    /** Remplace « Commenter » ; absent : le fichier ne s'annote pas ici. */
    annoter: (p: Plage, extrait: string) => void;
    /** Les lignes déjà annotées. */
    annotees: () => number[];
    /** À la place de l'éditeur : ce fichier ne se lit pas comme un texte. */
    sansTexte: () => JSX.Element;
  };
}

/** Ce que les morceaux de la carte partagent. */
export interface ContexteCode extends ContexteEdition {
  suivre: () => boolean;
  contenu: () => Contenu | null;
  contenus: () => Record<string, Entree[]>;
  tronques: () => ReadonlySet<string>;
  lireDossier: (chemin: string) => Promise<void>;
  ouverts: () => ReadonlySet<string>;
  basculer: (dossier: string) => void;
  saisir: (s: Saisie) => void;
  supprimer: (chemin: string) => void;
  /** Les versions qui ont touché ce fichier. */
  voirChangements: (chemin: string) => void;
  changementsDe: () => string | null;
  /** Ouvre le fil, prêt à écrire. */
  parler: () => void;
  /** Le dernier état de Git : l'onglet rouvert le montre pendant qu'il relit. */
  dernierGit: { lire: () => EtatGit | null; poser: (g: EtatGit) => void };
  /** Le réglage « Versions des fichiers » est à zéro. */
  sansHistorique: () => boolean;
  /** Les copies de travail des agents, si le projet en donne, et où ça se règle. */
  copies: SuiviCopies;
  /** Ce que les agents ont réservé (docs/reserves.md). */
  reserves: () => Reserve[];
  enCopie: () => boolean;
  regler: (reglage: string) => void;
  /** Les demandes de fusion (docs/code.md § 7). */
  github: SuiviGithub;
  ouvrirJournal: (nom: string, id: number, lire: () => Promise<string>) => void;
  /** Va à un autre onglet. */
  aller: (onglet: Onglet) => void;
}

export default function CodeVue(props: {
  sync: ProjectSync;
  id: string;
  /** Les agents du projet ; le premier est celui par défaut. */
  agents: AgentNomme[];
  onReglages: () => void;
  /** Comme pour les autres cartes : voir CarteVue. */
  entete: (actions: JSX.Element) => JSX.Element;
  onSupprimer?: () => void;
  repliees?: boolean;
  agrandie?: boolean;
  onAgrandir?: () => void;
  onPleinEcran?: () => void;
}) {
  const { sync } = props;
  const api = codeApi(sync.projectId);
  const brouillons = brouillonsDe(sync.projectId);
  const gardee = vueCodeGardee(sync.projectId, props.id);
  const [onglet, setOnglet] = createSignal<Onglet>(gardee.onglet);
  const [suivre, setSuivre] = createSignal(gardee.suivre);
  const [ouverts, setOuverts] = createSignal<ReadonlySet<string>>(new Set(gardee.ouverts));
  const [contenu, setContenu] = createSignal<Contenu | null>(gardee.chemin ? { t: "fichier", chemin: gardee.chemin } : null);
  createEffect(() => {
    const c = contenu();
    garderVueCode(sync.projectId, props.id, {
      onglet: onglet(),
      chemin: c?.t === "fichier" ? c.chemin : null,
      suivre: suivre(),
      ouverts: [...ouverts()],
    });
  });
  const seule = () => sync.readOnly();

  // ---- Ce qui se dit en haut de la carte --------------------------------------

  const avis = creerAvis();
  const { dire, echouer } = avis;

  // ---- Le disque, tel que lu ---------------------------------------------------

  const [disques, setDisques] = createSignal<Record<string, Fichier>>({});
  const [contenus, setContenus] = createSignal<Record<string, Entree[]>>({});
  const [tronques, setTronques] = createSignal<ReadonlySet<string>>(new Set());
  // Deux lectures qui se croisent : la dernière demandée l'emporte.
  const tours = new Map<string, number>();
  const tour = (cle: string) => {
    const n = (tours.get(cle) ?? 0) + 1;
    tours.set(cle, n);
    return () => tours.get(cle) === n;
  };
  const poserDisque = (f: Fichier) => setDisques((d) => ({ ...d, [f.chemin]: f }));
  const oublierDisque = (chemin: string) =>
    setDisques((d) => {
      const { [chemin]: _, ...reste } = d;
      return reste;
    });
  const relire = async (chemin: string) => {
    const aJour = tour(`f:${chemin}`);
    try {
      const f = await api.fichier(chemin);
      if (aJour()) poserDisque(f);
      return f;
    } catch (e) {
      if (aJour() && introuvable(e)) oublierDisque(chemin);
      throw e;
    }
  };
  const lireDossier = async (chemin: string) => {
    const aJour = tour(`d:${chemin}`);
    try {
      const { entrees, tronque } = await api.dossier(chemin);
      if (!aJour()) return;
      setContenus((c) => ({ ...c, [chemin]: entrees }));
      setTronques((t) => {
        const s = new Set(t);
        if (tronque) s.add(chemin);
        else s.delete(chemin);
        return s;
      });
    } catch (e) {
      // Un dossier disparu se voit dans celui qui le contenait.
      if (!introuvable(e) || chemin === "") throw e;
      setContenus((c) => {
        const { [chemin]: _, ...reste } = c;
        return reste;
      });
    }
  };
  const relireDossiers = (dossiers: string[]) => {
    for (const d of new Set(dossiers)) if (contenus()[d]) void lireDossier(d).catch(() => {});
  };
  const deplier = (dossiers: string[]) => {
    setOuverts((o) => new Set([...o, ...dossiers]));
    for (const d of dossiers) if (!contenus()[d]) void lireDossier(d).catch(() => {});
  };
  const basculer = (d: string) => {
    if (!ouverts().has(d)) return deplier([d]);
    setOuverts((o) => new Set([...o].filter((x) => x !== d)));
  };
  // Ce qui était déplié la dernière fois se relit.
  onMount(() => deplier([...ouverts()]));

  // ---- Ouvrir ------------------------------------------------------------------

  let visees = 0;
  const ouvrirFichier = (chemin: string, lignes?: Plage) => {
    setContenu({ t: "fichier", chemin, viser: { n: ++visees, lignes } });
    deplier(dossiersVers(chemin));
  };
  const [changementsDe, setChangementsDe] = createSignal<string | null>(null);
  const liaison = liaisonDe(sync);
  createEffect(
    on(liaison.demande, (d) => {
      if (d?.carte !== props.id || d.n === servie.get(sync)) return;
      servie.set(sync, d.n);
      setOnglet("fichiers");
      ouvrirFichier(d.chemin, d.lignes);
    }),
  );

  /** L'humain ouvre un fichier : les autres cartes et les agents l'apprennent. */
  const choisirFichier = (chemin: string, lignes?: Plage) => {
    ouvrirFichier(chemin, lignes);
    // Une carte d'avant n'a pas le droit de publier : elle s'en passe.
    if (!seule()) void carteApi.emettre(sync.projectId, props.id, SUJET_FICHIER, fichierOuvert(chemin, lignes)).catch(() => {});
  };

  // ---- En direct ---------------------------------------------------------------

  let geste = 0;
  const toucher = () => (geste = Date.now());
  const miens = new Map<string, number>();
  const aMoi = (chemin: string) => {
    miens.set(chemin, Date.now());
    avis.reessayer();
  };
  const travaille = createMemo(() =>
    Object.values(sync.chat().agents).some((a) => ["starting", "thinking", "waiting"].includes(a.state)),
  );
  let finTravail = 0;
  createEffect(on(travaille, (oui, avant) => avant && !oui && (finTravail = Date.now())));

  /** L'humain vient de toucher la carte, ou écrit : on ne lui change pas son fichier. */
  const occupe = () => {
    const c = contenu();
    return Date.now() - geste < MAINS_MS || (c?.t === "fichier" && !!brouillons.lire(c.chemin));
  };
  onCleanup(
    sync.surBus((m) => {
      const d = fichierDemande(m, props.id);
      if (!d) return;
      const montrer = () => {
        setOnglet("fichiers");
        ouvrirFichier(d.chemin, d.lignes);
      };
      if (occupe()) dire(tr("{nom} montre {nomDe}.", { nom: (m.evenement.de as { nom: string }).nom, nomDe: nomDe(d.chemin) }), { libelle: tr("Voir"), agir: montrer });
      else montrer();
    }),
  );
  const suivreAgent = async (chemin: string) => {
    const c = contenu();
    if (onglet() !== "fichiers" || (c?.t === "fichier" && c.chemin === chemin)) return;
    // Un fichier supprimé, une image : rien à suivre.
    const f = await relire(chemin).catch(() => null);
    if (f?.sorte !== "texte") return;
    if (occupe()) {
      dire(tr("{nomDe} vient de changer.", { nomDe: nomDe(chemin) }), { libelle: tr("Voir"), agir: () => ouvrirFichier(chemin) });
    } else ouvrirFichier(chemin);
  };
  const recevoir = (e: EvenementCode) => {
    if (e.fichiers) relireDossiers(e.fichiers.flatMap((c) => ["", ...dossiersVers(c)]));
    else relireDossiers(Object.keys(contenus()));
    const c = contenu();
    if (c?.t === "fichier" && (!e.fichiers || e.fichiers.includes(c.chemin))) void relire(c.chemin).catch(() => {});
    if (!suivre() || !(travaille() || Date.now() - finTravail < TRAINE_MS)) return;
    const suivant = aSuivre(e, (x) => Date.now() - (miens.get(x) ?? 0) < A_MOI_MS);
    if (suivant) void suivreAgent(suivant);
  };
  onCleanup(sync.surCode(recevoir));

  // ---- Créer, renommer, supprimer ----------------------------------------------

  const [saisie, setSaisie] = createSignal<Saisie | null>(null);
  const apresGeste = (...chemins: string[]) => {
    chemins.forEach(aMoi);
    relireDossiers(["", ...chemins.flatMap(dossiersVers)]);
  };
  const creer = async (chemin: string, texte = "") => {
    await api.ecrire(chemin, texte, null);
    apresGeste(chemin);
    ouvrirFichier(chemin);
  };
  const renommer = async (de: string, vers: string) => {
    if (de === vers) return;
    await api.renommer(de, vers);
    const suivi = (x: string) => (x === de || x.startsWith(`${de}/`) ? vers + x.slice(de.length) : x);
    brouillons.renommer(de, vers);
    oublierDisque(de);
    setOuverts((o) => new Set([...o].map(suivi)));
    const c = contenu();
    if (c && suivi(c.chemin) !== c.chemin) setContenu({ t: "fichier", chemin: suivi(c.chemin) });
    apresGeste(de, vers);
    for (const d of ouverts()) if (!contenus()[d]) void lireDossier(d).catch(() => {});
    dire(tr("{nomDe} s'appelle {valeur}.", { nomDe: nomDe(de), valeur: dossierDe(de) === dossierDe(vers) ? nomDe(vers) : vers }), {
      libelle: tr("Annuler||un geste"),
      agir: () => void renommer(vers, de).then(() => avis.effacer(), echouer),
    });
  };
  const [aSupprimer, setASupprimer] = createSignal<string | null>(null);
  const oter = async (chemin: string, texte: string | null) => {
    await api.supprimer(chemin);
    brouillons.effacer(chemin);
    oublierDisque(chemin);
    if (contenu()?.chemin === chemin) setContenu(null);
    apresGeste(chemin);
    dire(
      tr("{nomDe} supprimé.", { nomDe: nomDe(chemin) }),
      texte === null
        ? undefined
        : { libelle: tr("Annuler||un geste"), agir: () => void creer(chemin, texte).then(() => avis.effacer(), echouer) },
    );
  };
  /** Un texte se remet d'un clic ; le reste, et ce qui n'est pas enregistré, se confirme. */
  const supprimer = async (chemin: string) => {
    try {
      const { texte } = await relire(chemin);
      if (texte === null || brouillons.lire(chemin)) setASupprimer(chemin);
      else await oter(chemin, texte);
    } catch (e) {
      echouer(e);
    }
  };

  // ---- La page -------------------------------------------------------------------

  const [largeur, setLargeur] = createSignal(0);
  const etroit = () => largeur() > 0 && largeur() < ETROITE_PX;
  let corps!: HTMLDivElement;
  let recherche: HTMLInputElement | undefined;
  const mesure = new ResizeObserver(([e]) => setLargeur(e.contentRect.width));
  onMount(() => mesure.observe(corps));
  onCleanup(() => mesure.disconnect());

  // Ce que la carte sait faire d'une touche ou de la molette ne va pas au canevas.
  const surTouche = (e: KeyboardEvent) => {
    toucher();
    const ctrl = (e.ctrlKey || e.metaKey) && !e.altKey;
    if (ctrl && e.key.toLowerCase() === "p" && !e.shiftKey) {
      e.preventDefault();
      setOnglet("fichiers");
      if (etroit()) setContenu(null);
      queueMicrotask(() => recherche?.select());
    }
    retenirTouche(e);
  };
  const surMolette = (e: WheelEvent) => {
    toucher();
    retenirMolette(e);
  };

  const voirChangements = (chemin: string) => {
    setChangementsDe(chemin);
    setOnglet("changements");
    if (etroit()) setContenu(null);
  };
  const copies = suivreCopies(sync, api);
  const reserves = suivreReserves(sync).liste;
  const github = suivreGithub(sync.projectId);
  let dernierGit: EtatGit | null = null;
  const ctx: ContexteCode = {
    sync,
    api,
    brouillons,
    agents: () => props.agents,
    seule,
    etroit,
    suivre,
    contenu,
    ouvrirFichier: choisirFichier,
    ouvrirDiff: (chemin, source) => setContenu({ t: "diff", chemin, source }),
    fermerContenu: () => setContenu(null),
    disque: (chemin) => disques()[chemin],
    relire,
    poserDisque,
    contenus,
    tronques,
    lireDossier,
    ouverts,
    basculer,
    saisir: setSaisie,
    supprimer: (chemin) => void supprimer(chemin),
    voirChangements,
    changementsDe,
    dire,
    echouer,
    aMoi,
    parler: liaison.parler,
    dernierGit: { lire: () => dernierGit, poser: (g) => (dernierGit = g) },
    sansHistorique: liaison.sansHistorique,
    menu: (chemin, fermer) => {
      const f = disques()[chemin];
      return (
        <>
          <GesteMenu fermer={fermer} nom={tr("Qui l'a changé")} agir={() => voirChangements(chemin)} />
          <Show when={f}>
            <GesteMenu fermer={fermer} nom={tr("Ouvrir en carte")} agir={() => liaison.enCarte(chemin)} />
          </Show>
          <Show when={f?.ecriture && !seule()}>
            <GesteMenu fermer={fermer} nom={tr("Renommer")} agir={() => setSaisie({ t: "renommer", depart: chemin })} />
            <GesteMenu fermer={fermer} nom={tr("Supprimer")} danger agir={() => void supprimer(chemin)} />
          </Show>
        </>
      );
    },
    copies,
    reserves,
    enCopie: liaison.enCopie,
    regler: liaison.regler,
    github,
    ouvrirJournal: (chemin, id, lire) => setContenu({ t: "journal", chemin, id, lire }),
    aller: setOnglet,
  };
  const seulContenu = () => etroit() && !!contenu();
  /** Le contenu se recrée quand il montre autre chose, pas quand il change. */
  const cle = createMemo(() => {
    const c = contenu();
    if (c?.t === "journal") return `j ${c.id}`;
    return c && (c.t === "fichier" ? `f ${c.chemin}` : `d ${c.source.cle} ${c.chemin}`);
  });

  return (
    <>
      {props.entete(
        <ActionsCarte
          onReglages={props.onReglages}
          agrandie={props.agrandie}
          onAgrandir={props.onAgrandir}
          onPleinEcran={props.onPleinEcran}
          onSupprimer={props.onSupprimer}
          repliees={props.repliees}
        />,
      )}
      <div
        class="carte-corps code"
        classList={{ etroit: etroit() }}
        ref={(el) => {
          corps = el;
          el.addEventListener("keydown", surTouche);
          el.addEventListener("wheel", surMolette, { passive: true });
          el.addEventListener("pointerdown", toucher);
        }}
      >
        <Show when={!seulContenu()}>
          <div class="code-haut">
            <div class="code-onglets" role="tablist" aria-label={tr("Code du projet")}>
              {ONGLETS.map((o, i) => (
                <button
                  role="tab"
                  id={`${props.id}-${o.id}`}
                  aria-selected={onglet() === o.id}
                  tabindex={onglet() === o.id ? 0 : -1}
                  onClick={() => {
                    if (o.id === "changements") setChangementsDe(null);
                    setOnglet(o.id);
                  }}
                  // Pas l'écoute de Solid : les flèches n'arrivent pas jusqu'à la page.
                  on:keydown={(e: KeyboardEvent) => {
                    const pas = { ArrowRight: 1, ArrowLeft: ONGLETS.length - 1 }[e.key];
                    if (!pas) return;
                    const n = ONGLETS[(i + pas) % ONGLETS.length].id;
                    setOnglet(n);
                    document.getElementById(`${props.id}-${n}`)?.focus();
                  }}
                >
                  <Icone nom={o.icone} taille={15} />
                  {o.libelle}
                  <Show when={o.id === "copies" && nombreARelire(copies.liste() ?? [])}>
                    {(n) => (
                      <span class="code-compte" title={tr("{n} à relire", { n: n() })}>
                        {n()}
                      </span>
                    )}
                  </Show>
                </button>
              ))}
            </div>
            <button
              class="code-suivre"
              aria-pressed={suivre()}
              aria-label={tr("Suivre")}
              title={suivre() ? tr("La carte ouvre le fichier qu'un agent vient de changer") : tr("La carte reste sur le fichier ouvert")}
              onClick={() => setSuivre((s) => !s)}
            >
              <Icone nom="oeil" taille={15} />
              <span class="code-suivre-mot">{tr("Suivre")}</span>
            </button>
          </div>
        </Show>
        <Show when={brouillons.enDanger()}>
          <p class="code-avis attention" role="alert">
            <span>{tr("Ce navigateur n'a plus de place : enregistre tes textes avant de fermer la page.")}</span>
          </p>
        </Show>
        <AvisCarte a={avis} />
        <Show when={saisie()} keyed>
          {(s) => (
            <SaisieChemin
              saisie={s}
              onFermer={() => setSaisie(null)}
              onValider={async (chemin) => {
                await (s.t === "creer" ? creer(chemin) : renommer(s.depart, chemin));
                setSaisie(null);
              }}
            />
          )}
        </Show>
        <div class="code-panneaux">
          <Show when={!seulContenu()}>
            <section class="code-cote" role="tabpanel" aria-labelledby={`${props.id}-${onglet()}`}>
              <Switch>
                <Match when={onglet() === "fichiers"}>
                  <CodeFichiers ctx={ctx} recherche={(el) => (recherche = el)} />
                </Match>
                <Match when={onglet() === "changements"}>
                  <CodeChangements ctx={ctx} onTous={() => setChangementsDe(null)} travaille={travaille()} />
                </Match>
                <Match when={onglet() === "copies"}>
                  <CodeCopies ctx={ctx} />
                </Match>
                <Match when={onglet() === "git"}>
                  <CodeGit ctx={ctx} />
                </Match>
                <Match when={onglet() === "github"}>
                  <CodeGithub ctx={ctx} />
                </Match>
              </Switch>
            </section>
          </Show>
          <Show when={!etroit() || contenu()}>
            <section class="code-contenu" aria-label={tr("Contenu")}>
              <Show
                when={cle()}
                keyed
                fallback={
                  <div class="code-rien">
                    <Icone nom={{ fichiers: "document", changements: "historique", copies: "reunion", git: "branche", github: "bifurcation" }[onglet()] as NomIcone} taille={22} />
                    <p>
                      {
                        {
                          fichiers: tr("Choisis un fichier pour le lire ou le modifier."),
                          changements: tr("Choisis un changement pour voir ce qui a été écrit, bloc par bloc."),
                          copies: tr("Choisis un fichier pour voir ce qu'un agent a changé dans sa copie, avant de le reprendre."),
                          git: tr("Choisis un fichier pour voir ce qui a changé depuis le dernier commit."),
                          github: tr("Choisis une demande, puis un fichier pour le relire ligne à ligne."),
                        }[onglet()]
                      }
                    </p>
                    <Show when={onglet() === "fichiers" && suivre()}>
                      <p class="small">{tr("Quand un agent travaille, le fichier qu'il change s'ouvre ici.")}</p>
                    </Show>
                  </div>
                }
              >
                {(_cle) => {
                  const c = contenu()!;
                  if (c.t === "diff") return <CodeDifference ctx={ctx} chemin={c.chemin} source={c.source} />;
                  if (c.t === "journal") return <CodeJournal ctx={ctx} nom={c.chemin} lire={c.lire} />;
                  const viser = () => {
                    const x = contenu();
                    return x?.t === "fichier" ? x.viser : null;
                  };
                  return <CodeFichier ctx={ctx} chemin={c.chemin} viser={viser()} />;
                }}
              </Show>
            </section>
          </Show>
        </div>
        <Show when={aSupprimer()} keyed>
          {(chemin) => (
            <Portal>
            <Modal
              title={tr("Supprimer le fichier ?")}
              onClose={() => setASupprimer(null)}
              pied={
                <>
                  <button autofocus onClick={() => setASupprimer(null)}>{tr("Annuler")}</button>
                  <button
                    class="danger"
                    onClick={() => {
                      setASupprimer(null);
                      void oter(chemin, null).catch(echouer);
                    }}
                  >{tr("Supprimer")}</button>
                </>
              }
            >
              <p class="doc-suppression">
                {brouillons.lire(chemin)
                  ? tr("« {chemin} » a un texte que tu n'as pas enregistré : il part avec lui.", { chemin })
                  : tr("« {chemin} » n'est pas un texte : il ne se remet que depuis « Changements », s'il n'est pas trop gros.", { chemin })}
              </p>
            </Modal>
            </Portal>
          )}
        </Show>
      </div>
    </>
  );
}

/** Les demandes déjà servies : une carte recréée ne rouvre pas la dernière. */
const servie = new WeakMap<ProjectSync, number>();

function SaisieChemin(props: { saisie: Saisie; onFermer: () => void; onValider: (chemin: string) => Promise<void> }) {
  const creation = props.saisie.t === "creer";
  const [texte, setTexte] = createSignal(props.saisie.depart);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  let champ!: HTMLInputElement;
  onMount(() => {
    champ.focus({ preventScroll: true });
    // Le nom seul, sans son dossier ni son extension : c'est lui qu'on change.
    const debut = texte().lastIndexOf("/") + 1;
    const point = texte().lastIndexOf(".");
    champ.setSelectionRange(debut, point > debut ? point : texte().length);
  });
  const valider = async (e: Event) => {
    e.preventDefault();
    const lu = cheminSaisi(texte());
    if ("erreur" in lu) return setErreur(lu.erreur);
    setOccupe(true);
    try {
      await props.onValider(lu.chemin);
    } catch (x) {
      setErreur(dejaPris(x) ? tr("« {chemin} » existe déjà.", { chemin: lu.chemin }) : (x as Error).message);
      setOccupe(false);
    }
  };
  return (
    <form class="code-saisie" onSubmit={valider}>
      <label>
        <span class="small">{creation ? tr("Nouveau fichier") : tr("Renommer {joindre}", { joindre: joindre("", nomDe(props.saisie.depart)) })}</span>
        <input
          ref={champ}
          class="mono"
          value={texte()}
          placeholder="notes/idee.md"
          spellcheck={false}
          autocomplete="off"
          aria-invalid={!!erreur()}
          onInput={(e) => (setTexte(e.currentTarget.value), setErreur(null))}
          on:keydown={(e: KeyboardEvent) => {
            if (e.key !== "Escape") return;
            e.stopPropagation();
            props.onFermer();
          }}
        />
      </label>
      <button class="court primary" type="submit" disabled={occupe()}>
        {creation ? tr("Créer") : tr("Renommer")}
      </button>
      <button class="court" type="button" onClick={props.onFermer}>{tr("Annuler")}</button>
      <Show when={erreur()}>
        <p class="error small" role="alert">
          {erreur()}
        </p>
      </Show>
    </form>
  );
}
