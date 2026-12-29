// Un fichier ouvert dans la carte Fichier : son nom, ses gestes, ses versions,
// et la vue qui lui va. Un texte passe par l'éditeur de la carte Code : mêmes
// brouillons, mêmes conflits, mêmes propositions aux agents.

import {
  type JSX,
  Match,
  Show,
  Suspense,
  Switch,
  createEffect,
  createMemo,
  createSignal,
  lazy,
  on,
  onCleanup,
  onMount,
} from "solid-js";

import type { brouillonsDe } from "../../brouillons";
import { type Fichier, concerne, dossierDe, nomDe, taille } from "../../code";
import { type CodeApi, introuvable } from "../../codeApi";
import {
  type Endroit,
  type Infos,
  type Mode,
  type RangVersion,
  type Source,
  type Vue,
  type VueGardee,
  apresVersion,
  estTexte,
  garderVueFichier,
  instantLu,
  modeleFichier,
  modesDe,
  montrerIci,
  versionRemise,
  vueFichierGardee,
} from "../../fichier";
import type { FichierApi } from "../../fichierApi";
import { lignes as enLignes } from "../../differences";
import { type Plage, liaisonDe } from "../../liaisonCode";
import type { AgentNomme } from "../../notifier";
import type { ProjectSync } from "../../sync";
import type { creerAvis } from "../avisCarte";
import CodeDifference, { Echec, type SourceDiff } from "../CodeDifference";
import CodeEditeur from "../CodeEditeur";
import CodeFichier from "../CodeFichier";
import type { ContexteEdition } from "../CodeVue";
import Icone from "../Icone";
import MenuBouton, { GesteMenu } from "../MenuBouton";
import { creerAnnoter } from "./annoter";
import Annotations, { BoutonAnnotations } from "./Annotations";
import type { ContexteFichier } from "./contexte";
import DocumentMd from "./DocumentMd";
import VueImage, { Attente } from "./Image";
import VueMedia from "./Media";
import VueMermaid from "./Mermaid";
import { creerOuvrirAvec } from "./OuvrirAvec";
import { Rien, Segments, Telecharger, telecharger } from "./Outils";
import VuePage from "./Page";
import VueTable from "./Table";
import Versions from "./Versions";
import { tr } from "../../langues/langue";

const VuePdf = lazy(() => import("./Pdf"));
const VueBureau = lazy(() => import("./Bureau"));
const Comparer = lazy(() => import("./Comparer"));

export interface PropsOuvert {
  sync: ProjectSync;
  id: string;
  chemin: string;
  api: FichierApi;
  code: CodeApi;
  brouillons: ReturnType<typeof brouillonsDe>;
  agents: AgentNomme[];
  avis: ReturnType<typeof creerAvis>;
  etroit: () => boolean;
  /** L'humain vient de toucher la carte. */
  occupe: () => boolean;
  onAutre: () => void;
}

/** Les fichiers où un endroit se désigne : une zone, des lignes, un instant. */
const S_ANNOTE = new Set<Vue>(["pdf", "document", "image", "audio", "video", "texte", "markdown", "mermaid", "html"]);

/** Une ligne au-delà ne se marque plus : le début suffit. */
const suite = (de: number, a: number) => Array.from({ length: Math.min(a - de, 500) + 1 }, (_, i) => de + i);

/** Les demandes déjà servies : une carte recréée ne refait pas la dernière. */
const servie = new WeakMap<ProjectSync, number>();

export default function Ouvert(props: PropsOuvert) {
  const { sync, id, chemin, api, code, brouillons, avis } = props;
  const { dire, echouer } = avis;
  const liaison = liaisonDe(sync);
  const seule = () => sync.readOnly();
  const [gardee, setGardee] = createSignal<VueGardee>(vueFichierGardee(sync.projectId, id, chemin));
  const garder = (plus: VueGardee) => {
    setGardee((g) => ({ ...g, ...plus }));
    garderVueFichier(sync.projectId, id, chemin, plus);
  };

  // ---- Le disque, et la version qu'on regarde ----------------------------------------

  const [disque, setDisque] = createSignal<Infos | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  let tour = 0;
  const lire = async () => {
    const n = ++tour;
    try {
      const i = await api.infos(chemin);
      if (n !== tour) return;
      setErreur(null);
      setDisque(i);
    } catch (e) {
      if (n === tour) setErreur((e as Error).message);
    }
  };
  onMount(lire);

  const [version, setVersion] = createSignal<{ rang: RangVersion; infos: Infos } | null>(null);
  const [diff, setDiff] = createSignal<SourceDiff | null>(null);
  const source = (): Source | null => {
    const r = version()?.rang;
    return r ? { version: r.version.id, cote: r.cote } : null;
  };
  const infos = () => version()?.infos ?? disque()!;
  const choisirVersion = async (rang: RangVersion) => {
    try {
      const i = await api.infos(chemin, { version: rang.version.id, cote: rang.cote });
      avis.effacer();
      setEndroit(null);
      setDiff(null);
      setCompare(false);
      setVersion({ rang, infos: i });
    } catch (e) {
      echouer(e);
    }
  };
  const quitterVersion = () => {
    setEndroit(null);
    setDiff(null);
    setCompare(false);
    setVersion(null);
  };
  /** La version est déjà celle du disque : rien à remettre ni à comparer. */
  const pareille = () => !!version() && !!disque()?.existe && version()!.infos.empreinte === disque()!.empreinte;
  const [remet, setRemet] = createSignal(false);
  const revenir = async () => {
    const r = version()!.rang;
    setRemet(true);
    try {
      const avant = await api.infos(chemin);
      const [neuf, ancien] = await Promise.all([api.octets(chemin, source()), avant.existe ? api.octets(chemin) : null]);
      const { empreinte } = await api.remplacer(chemin, neuf, avant.existe ? avant.empreinte : "");
      await lire();
      quitterVersion();
      const defaire = async () => {
        if (ancien) await api.remplacer(chemin, ancien, empreinte);
        else await code.supprimer(chemin);
        await lire();
        dire(tr("Le fichier est revenu comme avant ce retour."));
      };
      dire(versionRemise(r), {
        libelle: tr("Annuler||un geste"),
        agir: () => void defaire().catch(echouer),
      });
    } catch (e) {
      echouer(e);
    }
    setRemet(false);
  };
  /** Une image ou un PDF se compare à l'œil. */
  const [compare, setCompare] = createSignal(false);
  /** Comment cette version se compare au disque, s'il y a de quoi. */
  const comparable = (): "texte" | "image" | null => {
    const [d, v] = [disque(), version()?.infos];
    if (!d?.existe || !v?.existe || pareille()) return null;
    if (estTexte(d.vue) && estTexte(v.vue)) return "texte";
    return d.vue === v.vue && (v.vue === "image" || v.vue === "pdf") ? "image" : null;
  };
  const comparer = () => {
    if (comparable() === "image") return setCompare((c) => !c);
    const { rang } = version()!;
    const s = source()!;
    setDiff({
      cle: `vd${s.version}${s.cote}`,
      titre: tr("{version}, comparé au disque", { version: apresVersion(rang) }),
      vivante: true,
      parBloc: true,
      lire: async () => ({
        avant: await (await api.octets(chemin, s)).text(),
        apres: (await code.fichier(chemin)).texte,
        garde: true,
      }),
    });
  };

  // ---- Le texte, pour l'éditeur de la carte Code -------------------------------------

  const [lu, setLu] = createSignal<Fichier | undefined>();
  let tourTexte = 0;
  const relire = async () => {
    const n = ++tourTexte;
    try {
      const f = await code.fichier(chemin);
      if (n === tourTexte) setLu(f);
      return f;
    } catch (e) {
      if (n === tourTexte && introuvable(e)) setLu(undefined);
      throw e;
    }
  };
  onCleanup(
    sync.surCode((e) => {
      if (!concerne(e, chemin)) return;
      void lire();
      if (lu()) void relire().catch(() => {});
    }),
  );
  onCleanup(() => (tour = tourTexte = -1));

  // ---- Où aller ----------------------------------------------------------------------

  const [endroit, setEndroit] = createSignal<{ n: number; endroit: Endroit } | null>(null);
  let demandes = 0;
  const aller = (e: Endroit) => {
    if (version()) quitterVersion();
    setDiff(null);
    // Les lignes d'une page se lisent dans sa source.
    if (e.lignes && disque()?.vue === "html") garder({ mode: "source" });
    setEndroit({ n: ++demandes, endroit: e });
  };
  createEffect(
    on(liaison.demandeFichier, (d) => {
      if (d?.carte !== id || d.n === servie.get(sync)) return;
      servie.set(sync, d.n);
      aller(d.endroit);
    }),
  );
  const lieu = (e: Endroit) =>
    e.page ? tr("la page {page}", { page: e.page }) : e.lignes ? tr("la ligne {ligne}", { ligne: e.lignes.de }) : e.instant !== undefined ? tr("l'instant {instant}", { instant: instantLu(e.instant) }) : tr("ce fichier");
  onCleanup(
    sync.surBus((m) => {
      const e = montrerIci(m, id, chemin);
      if (!e) return;
      if (!props.occupe()) return aller(e);
      dire(tr("{nom} montre {lieu}.", { nom: (m.evenement.de as { nom: string }).nom, lieu: lieu(e) }), { libelle: tr("Voir"), agir: () => aller(e) });
    }),
  );

  // ---- Lecture, source, ou les deux --------------------------------------------------

  const modes = createMemo(() => modesDe(infos()?.vue ?? "autre").filter((m) => m.id !== "deux" || !props.etroit()));
  const mode = createMemo((): Mode => {
    const voulu = gardee().mode ?? "rendu";
    return modes().find((m) => m.id === voulu)?.id ?? modes()[0]?.id ?? "source";
  });
  const changerMode = (m: Mode) => {
    setEndroit(null);
    garder({ mode: m });
  };

  // ---- La page -------------------------------------------------------------------------

  const [barre, setBarre] = createSignal<HTMLElement>();
  const annoter = creerAnnoter({ sync, id, chemin, agents: () => props.agents, dire, aller });
  const annotable = () => !seule() && !version() && !diff() && !!infos()?.existe;
  const f: ContexteFichier = {
    sync,
    id,
    chemin,
    api,
    code,
    infos,
    source,
    etroit: props.etroit,
    annoter,
    annotable,
    barre,
    seule,
    gardee,
    garder,
    endroit,
    dire,
    echouer,
    ouvrir: (c, lignes) => liaison.enCarte(c, lignes && { lignes }),
  };

  const avec = creerOuvrirAvec(f, () => !seule() && !version() && !diff() && !!disque()?.existe, avis.effacer);

  /** Les gestes qui valent pour tout fichier. */
  const gestes = (_chemin: string, fermer: () => void) => (
    <>
      <Show when={infos()?.existe}>
        <GesteMenu fermer={fermer} nom={version() ? tr("Télécharger cette version") : tr("Télécharger")} agir={() => telecharger(f)} />
      </Show>
      <Show when={disque()?.existe && estTexte(disque()!.vue)}>
        <GesteMenu fermer={fermer} nom={tr("Ouvrir dans la carte Code")} agir={() => liaison.ouvrir(chemin)} />
      </Show>
      <Show when={!seule()}>
        <GesteMenu fermer={fermer} nom={tr("Choisir un autre fichier")} agir={props.onAutre} />
      </Show>
    </>
  );
  /** La carte porte d'ordinaire le nom du fichier : il ne s'y répète pas. */
  const nomme = () => sync.state.elements[id]?.text.trim() === nomDe(chemin);
  const Tete = (p: { detail?: JSX.Element; children: JSX.Element }) => {
    const mot = () => p.detail ?? dossierDe(chemin);
    return (
      <header class="code-tete fichier-tete">
        <Show when={!nomme() || mot()}>
          <span class="code-titre" title={chemin}>
            <Show when={!nomme()}>
              <strong>{nomDe(chemin)}</strong>
            </Show>
            <span class="muted small">{mot()}</span>
          </span>
        </Show>
        <Show when={!diff() && infos()?.existe}>
          <div class="fichier-outils" role="toolbar" aria-label={tr("Affichage du fichier")}>
            <Show when={modes().length > 1}>
              <Segments libelle={tr("Façon de le montrer")} valeur={mode()} options={modes()} onChange={changerMode} />
            </Show>
            <span
              class="fichier-commandes"
              ref={(e) => {
                setBarre(e);
                onCleanup(() => setBarre((b) => (b === e ? undefined : b)));
              }}
            />
          </div>
        </Show>
        <span class="code-tete-gestes">
          <avec.Bouton />
          <Show when={annoter.liste().length > 0 || (annotable() && S_ANNOTE.has(infos().vue))}>
            <BoutonAnnotations f={f} />
          </Show>
          <Versions sync={sync} code={code} chemin={chemin} montree={version()?.rang ?? null} onChoisir={(r) => void choisirVersion(r)} />
          {p.children}
        </span>
      </header>
    );
  };
  const MenuFichier = () => (
    <MenuBouton icone="points" libelle={tr("Autres gestes sur ce fichier")} taille={16}>
      {(fermer) => gestes(chemin, fermer)}
    </MenuBouton>
  );

  const ctx: ContexteEdition = {
    sync,
    api: code,
    brouillons,
    agents: () => props.agents,
    seule,
    etroit: props.etroit,
    ouvrirFichier: () => setDiff(null),
    ouvrirDiff: (_c, s) => setDiff(s),
    fermerContenu: () => setDiff(null),
    disque: lu,
    relire,
    poserDisque: (d) => {
      setLu(d);
      void lire();
    },
    dire,
    echouer,
    aMoi: avis.reessayer,
    menu: gestes,
    habit: {
      tete: Tete,
      corps: (p) => <CorpsTexte f={f} mode={mode()} texte={p.texte()} editeur={p.editeur} onChoix={p.onChoix} pied={p.pied} />,
      annoter: (p, extrait) => void annoter.commencer({ lignes: [p.de, p.a] }, extrait),
      annotees: () => annoter.liste().flatMap((a) => (a.etat === "ouverte" && a.ou.lignes ? suite(...a.ou.lignes) : [])),
      sansTexte: () => <SansVue f={f} mot={tr("Ce texte est trop gros pour s'ouvrir ici.")} />,
    },
  };

  const brouillon = () => brouillons.lire(chemin);
  /** Ce qui se montre ; la vue ne se recrée que si cela change. */
  const quoi = createMemo(() => {
    const d = diff();
    if (d) return `diff ${d.cle}`;
    const i = infos();
    if (!i) return erreur() ? "erreur" : "attente";
    if (!version() && (i.existe ? estTexte(i.vue) && !(i.vue === "html" && mode() === "rendu") : !!brouillon())) return "texte";
    if (!i.existe) return "absent";
    if (compare() && comparable()) return "compare";
    return `vue ${i.vue} ${source()?.version} ${source()?.cote} ${i.vue === "html" ? mode() : ""}`;
  });

  const Montre = () => (
    <Show when={quoi()} keyed>
      {(q) => {
        if (q.startsWith("diff")) return <CodeDifference ctx={ctx} chemin={chemin} source={diff()!} />;
        if (q === "erreur") return <Echec texte={erreur()!} onReessayer={lire} />;
        if (q === "attente") return <p class="code-attente">{tr("Chargement…")}</p>;
        if (q === "texte") return <CodeFichier ctx={ctx} chemin={chemin} viser={endroit() && { n: endroit()!.n, lignes: endroit()!.endroit.lignes }} />;
        return (
          <>
            <Tete detail={!version() && !infos().ecriture && infos().existe ? tr("Lecture seule") : undefined}>
              <MenuFichier />
            </Tete>
            <Show when={version()}>
              {(v) => (
                <div class="code-avis fichier-version" role="status">
                  <span>
                    <strong>{apresVersion(v().rang)}</strong>
                    <Show when={pareille()}>
                      <span class="muted">{" "}{tr("Le fichier est ainsi en ce moment.")}</span>
                    </Show>
                  </span>
                  <span class="code-avis-gestes">
                    <Show when={!pareille() && !seule() && infos().existe}>
                      <button class="court" disabled={remet()} onClick={revenir}>
                        <Icone nom="annuler" taille={14} />
                        {remet() ? tr("Un instant…") : tr("Revenir à cette version")}
                      </button>
                    </Show>
                    <Show when={comparable()}>
                      <button class="court" onClick={comparer}>
                        {compare() ? tr("Voir la version") : tr("Comparer")}
                      </button>
                    </Show>
                    <button class="court" onClick={quitterVersion}>{tr("Fermer")}</button>
                  </span>
                </div>
              )}
            </Show>
            <Show when={!version() && infos().vue === "html" && brouillon()}>
              <div class="code-avis attention" role="status">
                <span>{tr("Tu as un texte pas enregistré : la page montre encore celui du disque.")}</span>
                <button class="court" onClick={() => changerMode("source")}>{tr("Voir la source")}</button>
              </div>
            </Show>
            <Show when={q !== "absent"} fallback={<Absent chemin={chemin} seule={seule()} version={!!version()} onAutre={props.onAutre} />}>
              <Show when={q === "compare"} fallback={<Contenu f={f} mode={mode()} />}>
                <Suspense fallback={<p class="code-attente">{tr("Chargement…")}</p>}>
                  <Comparer f={f} empreinteDisque={disque()!.empreinte} />
                </Suspense>
              </Show>
            </Show>
          </>
        );
      }}
    </Show>
  );
  return (
    <div class="fichier-cadre">
      <div class="fichier-principal">
        <avec.Avis />
        <Montre />
      </div>
      <Show when={annoter.ouvert()}>
        <Annotations f={f} />
      </Show>
    </div>
  );
}

function Absent(props: { chemin: string; seule: boolean; version: boolean; onAutre: () => void }) {
  return (
    <Rien icone="document" titre={tr("« {nom} » n'est pas là.", { nom: nomDe(props.chemin) })}>
      <Show when={!props.version} fallback={<p>{tr("Le fichier n'existait pas dans cette version.")}</p>}>
        <p>{tr("La carte l'attend : il s'affichera dès qu'il existera.")}</p>
        <Show when={dossierDe(props.chemin)}>
          <p class="mono small">{props.chemin}</p>
        </Show>
        <Show when={!props.seule}>
          <button class="court" onClick={props.onAutre}>{tr("Choisir un autre fichier")}</button>
        </Show>
      </Show>
    </Rien>
  );
}

/** La vue d'un fichier qui ne passe pas par l'éditeur, ou d'une version. */
function Contenu(props: { f: ContexteFichier; mode: Mode }) {
  const { f } = props;
  const vue = f.infos().vue;
  return (
    <Suspense fallback={<p class="code-attente">{tr("Chargement…")}</p>}>
      <Switch fallback={<SansVue f={f} />}>
        <Match when={vue === "html" && props.mode === "rendu"}>
          <VuePage f={f} />
        </Match>
        <Match when={estTexte(vue)}>
          <TexteVersion f={f} mode={props.mode} />
        </Match>
        <Match when={vue === "pdf"}>
          <VuePdf f={f} />
        </Match>
        <Match when={vue === "document"}>
          <VueBureau f={f} />
        </Match>
        <Match when={vue === "image"}>
          <VueImage f={f} />
        </Match>
        <Match when={vue === "table" || vue === "classeur"}>
          <VueTable f={f} />
        </Match>
        <Match when={vue === "audio" || vue === "video"}>
          <VueMedia f={f} />
        </Match>
        <Match when={vue === "modele" && modeleFichier(f.infos())}>{(m) => <DansModele f={f} modele={m()} />}</Match>
      </Switch>
    </Suspense>
  );
}

function CorpsTexte(props: {
  f: ContexteFichier;
  mode: Mode;
  texte: string;
  editeur: () => JSX.Element;
  onChoix?: (p: Plage | null) => void;
  pied?: () => JSX.Element;
}) {
  onMount(() => {
    onCleanup(props.f.annoter.poserVue({ etendue: () => ({ lignes: enLignes(props.texte).length }) }));
  });
  const dessin = () => props.f.infos().vue === "mermaid";
  const Rendu = () => (
    <Show when={dessin()} fallback={<DocumentMd f={props.f} texte={props.texte} onChoix={props.onChoix} />}>
      <VueMermaid f={props.f} texte={props.texte} />
    </Show>
  );
  return (
    <>
      <div class="fichier-corps" data-mode={props.mode}>
        <Show when={props.mode !== "rendu"}>
          <div class="fichier-source">{props.editeur()}</div>
        </Show>
        <Show when={props.mode !== "source"}>
          <div class="fichier-rendu">
            <Rendu />
          </div>
        </Show>
      </div>
      {/* Un dessin n'a pas de lignes à choisir. */}
      <Show when={props.mode !== "rendu" || !dessin()}>{props.pied?.()}</Show>
    </>
  );
}

/** Le texte d'une version : il se lit, il ne se modifie pas. */
function TexteVersion(props: { f: ContexteFichier; mode: Mode }) {
  const { f } = props;
  const [texte, setTexte] = createSignal<string | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const lire = async () => {
    setErreur(null);
    try {
      setTexte(await (await f.api.octets(f.chemin, f.source())).text());
    } catch (e) {
      setErreur((e as Error).message);
    }
  };
  onMount(lire);
  return (
    <Show when={texte() !== null} fallback={<Attente erreur={erreur()} onReessayer={lire} />}>
      <CorpsTexte
        f={f}
        mode={props.mode}
        texte={texte()!}
        editeur={() => <CodeEditeur chemin={f.chemin} texte={texte()!} lectureSeule onChange={() => {}} onChoix={() => {}} />}
      />
    </Show>
  );
}

function DansModele(props: { f: ContexteFichier; modele: { id: string; nom: string; ici: string } }) {
  const { f } = props;
  const [occupe, setOccupe] = createSignal(false);
  const ouvrir = async () => {
    setOccupe(true);
    try {
      await liaisonDe(f.sync).modele(props.modele.id, f.chemin, f.id);
    } catch (e) {
      f.echouer(e);
    }
    setOccupe(false);
  };
  return (
    <Rien icone="carte" titre={tr("Ce fichier s'ouvre {ici}.", { ici: props.modele.ici })}>
      <p>{tr("La carte « {nom} » sait le montrer.", { nom: props.modele.nom })}</p>
      <Show when={!f.seule()}>
        <button class="court primary" disabled={occupe()} onClick={ouvrir}>{tr("Ouvrir {ici}", { ici: props.modele.ici })}</button>
      </Show>
      <Telecharger f={f} />
    </Rien>
  );
}

/** Un fichier que la carte ne sait pas montrer : sa taille, et le prendre. */
function SansVue(props: { f: ContexteFichier; mot?: string }) {
  return (
    <Rien icone="document" titre={nomDe(props.f.chemin)}>
      <p>{taille(props.f.infos().taille)}</p>
      <Show when={props.mot}>
        <p>{props.mot}</p>
      </Show>
      <Telecharger f={props.f} />
    </Rien>
  );
}
