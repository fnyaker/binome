// Une image ouverte dans la carte Image (docs/images.md § 1) : elle se voit avec
// ses retouches, qui ne changent rien au disque avant d'être enregistrées.

import { Match, Show, Suspense, Switch, createEffect, createMemo, createSignal, lazy, on, onCleanup, onMount } from "solid-js";

import { type Zone } from "../../annotations";
import { concerne, dossierDe, nomDe, taille as poidsLu } from "../../code";
import { type Infos, type VueGardee, garderVueFichier, vueFichierGardee } from "../../fichier";
import type { FichierApi } from "../../fichierApi";
import {
  type Operation, type Taille, type Travail, VERSION_GARDEE, aEnvoyer, cheminAvant, estJpeg, fauteNom, lirePile, nomVoisin, rapportDe, regler, seRemplace, titreImage, uneALaFois,
} from "../../image";
import type { ImageApi } from "../../imageApi";
import { liaisonDe } from "../../liaisonCode";
import { touchesVues } from "../../raccourcis";
import * as S from "../../schema";
import type { ProjectSync } from "../../sync";
import type { creerAvis } from "../avisCarte";
import { Echec } from "../CodeDifference";
import { Nombre } from "../Champs";
import MenuBouton, { GesteMenu } from "../MenuBouton";
import type { ContexteFichier } from "../fichier/contexte";
import { creerOuvrirAvec } from "../fichier/OuvrirAvec";
import { Loupe } from "../fichier/Image";
import { Bouton, Rien, Segments } from "../fichier/Outils";
import CadreZone from "./CadreZone";
import PanneauModele, { type Modeles } from "./Modele";
import Outils, { type Pile } from "./Outils";
import PanneauScript, { type Langage, type Scripts } from "./Script";
import { tr } from "../../langues/langue";

const Comparer = lazy(() => import("../fichier/Comparer"));

/** Le plus long côté d'un aperçu ; de près, l'image se demande plus nette. */
const APERCU = 1600;
const DE_PRES = 4096;

type Panneau = "outils" | "modele" | "script";
const PANNEAUX: { id: Panneau; libelle: string; titre: string }[] = [
  { id: "outils", libelle: tr("Outils"), titre: tr("Des calculs exacts : rien n'est inventé") },
  { id: "modele", libelle: tr("Modèle||IA"), titre: tr("Un modèle d'images redessine d'après ta consigne") },
  { id: "script", libelle: tr("Script"), titre: tr("ImageMagick ou Python, dans un conteneur") },
];

export default function Retouche(props: {
  sync: ProjectSync;
  id: string;
  chemin: string;
  api: ImageApi;
  fichiers: FichierApi;
  avis: ReturnType<typeof creerAvis>;
  modeles: Modeles;
  etroit: () => boolean;
  seule: () => boolean;
  /** Un travail court pour cette carte. */
  occupe: () => boolean;
  compare: () => boolean;
  setCompare: (oui: boolean) => void;
  /** Retient un travail qui vient de partir. */
  onTravail: (t: Travail) => void;
  onAutre: () => void;
  onNouvelle: () => void;
}) {
  const { sync, id, api, fichiers, avis } = props;
  const { dire, echouer } = avis;
  const el = () => sync.state.elements[id];
  const pareilles = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
  const ecrite = createMemo(() => (el() ? lirePile(el()) : []), [], { equals: pareilles });
  const avant = createMemo(() => el() && cheminAvant(el()));
  const [enMain, setEnMain] = createSignal<Operation[] | null>(null);
  const pile = createMemo(() => enMain() ?? ecrite());
  createEffect(on(ecrite, () => setEnMain(null), { defer: true }));

  const ecrirePile = (p: Operation[], message: string, suite?: string) => {
    if (pareilles(p, ecrite())) return setEnMain(null);
    if (!avis.avis()?.erreur) avis.effacer();
    setEnMain(p);
    sync.edit((d) => S.ecrireEtatCarte(d, id, "operations", p.length > 0 ? p : null), message, suite);
  };
  /** Passe à une autre image, en un geste à annuler. */
  const passer = (vers: string, ancien: string | null, message: string) => {
    const titre = titreImage(el().text, props.chemin, vers);
    sync.edit((d) => {
      S.choisirFichier(d, id, vers, titre);
      S.ecrireEtatCarte(d, id, "operations", null);
      S.ecrireEtatCarte(d, id, "avant", ancien);
    }, message);
  };

  // ---- Le fichier, sur le disque ------------------------------------------------------

  const [infos, setInfos] = createSignal<Infos | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  let tour = 0;
  const lire = async () => {
    const n = ++tour;
    try {
      const i = await fichiers.infos(props.chemin);
      if (n === tour) (setErreur(null), setInfos(i));
    } catch (e) {
      if (n === tour) setErreur((e as Error).message);
    }
  };
  onCleanup(sync.surCode((e) => concerne(e, props.chemin) && void lire()));

  // ---- L'aperçu -------------------------------------------------------------------------

  const [panneau, setPanneau] = createSignal<Panneau>("outils");
  const [ouverte, setOuverte] = createSignal<number | null>(null);
  /** L'opération dont la zone se règle : l'image se montre alors juste avant elle. */
  const [enZone, setEnZone] = createSignal<number | null>(null);
  const [zoneModele, setZoneModele] = createSignal<Zone | null>(null);
  const [zoneEnMain, setZoneEnMain] = createSignal<Zone | null>(null);
  const [proportions, setProportions] = createSignal("libre");
  /** Celle qui existe encore, dans le panneau ouvert. */
  const etape = () => {
    const i = enZone();
    const o = i === null || panneau() !== "outils" || props.seule() ? undefined : pile()[i];
    return o && "zone" in o && o.zone ? i : null;
  };
  createEffect(
    on(() => props.chemin, (_, d) => {
      setInfos(null);
      setOuverte(null);
      setEnZone(null);
      void lire();
      if (d !== undefined) props.setCompare(false);
      return true;
    }),
  );

  const [gardee, setGardee] = createSignal<VueGardee>(vueFichierGardee(sync.projectId, id, props.chemin));
  const [vue, setVue] = createSignal<{ src: string; taille: Taille | null; etape: number | null; chemin: string } | null>(null);
  const vraie = createMemo(() => vue()?.taille ?? null);
  const cote = () => {
    const z = gardee().zoom;
    const t = vraie();
    return typeof z === "number" && t && z * Math.max(t.w, t.h) > APERCU ? DE_PRES : APERCU;
  };
  interface Demande {
    chemin: string;
    empreinte: string;
    operations: Operation[];
    etape: number | null;
    cote: number;
  }
  const [calcule, setCalcule] = createSignal(false);
  const [refus, setRefus] = createSignal<string | null>(null);
  let parti = false;
  let courante: string | undefined;
  const demander = uneALaFois(async (d: Demande) => {
    if (parti) return;
    setCalcule(true);
    try {
      const { image, taille } = await api.apercu(d.chemin, d.operations, d.cote);
      if (parti || d.chemin !== props.chemin) return;
      const ancienne = courante;
      courante = URL.createObjectURL(image);
      setVue({ src: courante, taille, etape: d.etape, chemin: d.chemin });
      setRefus(null);
      if (ancienne) setTimeout(() => URL.revokeObjectURL(ancienne), 1000);
    } catch (e) {
      if (!parti && d.chemin === props.chemin) setRefus((e as Error).message);
    } finally {
      if (!parti) setCalcule(false);
    }
  });
  const demande = createMemo(
    (): Demande | null => {
      const i = infos();
      if (!i?.existe || i.chemin !== props.chemin) return null;
      const e = etape();
      return { chemin: i.chemin, empreinte: i.empreinte, operations: aEnvoyer(e === null ? pile() : pile().slice(0, e)), etape: e, cote: cote() };
    },
    null,
    { equals: pareilles },
  );
  createEffect(() => demande() && demander(demande()!));
  onCleanup(() => {
    parti = true;
    tour = -1;
    if (courante) URL.revokeObjectURL(courante);
  });
  const montree = () => (vue()?.chemin === props.chemin ? vue() : null);
  const utiles = createMemo(() => aEnvoyer(pile()));

  /** La zone à montrer sur l'image, une fois l'image d'avant elle arrivée. */
  const zone = (): Zone | null => {
    const v = montree();
    if (!v || props.seule()) return null;
    if (panneau() === "modele") return v.etape === null ? (zoneEnMain() ?? zoneModele()) : null;
    const o = etape() !== null && v.etape === etape() ? pile()[etape()!] : undefined;
    return o && "zone" in o ? (o.zone ?? null) : null;
  };
  const coupe = () => panneau() === "outils" && etape() !== null && pile()[etape()!].op === "recadrer";
  const Dessus = () => (
    <Show when={zone()}>
      {(z) => (
        <CadreZone
          zone={z()}
          coupe={coupe()}
          rapport={coupe() && vraie() ? rapportDe(proportions(), vraie()!) : null}
          onBouge={(n) => {
            if (panneau() === "modele") setZoneEnMain(n);
            else setEnMain(n && regler(ecrite(), etape()!, { zone: n }));
          }}
          onPose={(n) => {
            if (panneau() === "modele") (setZoneModele(n), setZoneEnMain(null));
            else ecrirePile(regler(ecrite(), etape()!, { zone: n }), tr("zone réglée"));
          }}
        />
      )}
    </Show>
  );
  const p: Pile = {
    pile,
    essayer: setEnMain,
    ecrire: ecrirePile,
    ouverte,
    ouvrir: setOuverte,
    enZone: etape,
    setEnZone,
    taille: vraie,
    proportions,
    setProportions,
  };

  // ---- Enregistrer ------------------------------------------------------------------------

  const [enregistre, setEnregistre] = createSignal(false);
  /** Sous un autre nom, ou un remplacement qui ne se rattrapera pas. */
  const [question, setQuestion] = createSignal<"nom" | "remplacer" | null>(null);
  const occupe = () => props.occupe() || enregistre();
  const pendant = async (faire: () => Promise<void>) => {
    if (enregistre()) return;
    setEnregistre(true);
    avis.effacer();
    try {
      await faire();
    } catch (e) {
      echouer(e);
    }
    setEnregistre(false);
  };
  const copier = async (vers = "", qualite?: number) => {
    const de = props.chemin;
    const r = await api.enregistrer({ chemin: de, operations: aEnvoyer(ecrite()), vers, ...(qualite && { qualite }) });
    passer(r.chemin, de, tr("copie enregistrée"));
    return r.chemin;
  };
  const enregistrerCopie = (vers?: string, qualite?: number) =>
    pendant(async () => {
      const chemin = await copier(vers, qualite);
      setQuestion(null);
      dire(tr("Copie enregistrée : {chemin}. L'image d'avant n'a pas changé.", { chemin }));
    });
  /** Pourquoi l'ancienne image ne se retrouverait pas ensuite. */
  const sansRetour = (): string | null => {
    if (liaisonDe(sync).sansHistorique()) return tr("Binome ne garde pas de versions dans ce projet : l'ancienne image sera perdue.");
    const poids = infos()?.taille ?? 0;
    return poids > VERSION_GARDEE ? tr("Ce fichier pèse {poidsLu} : au-delà de 5 Mio, l'ancienne version n'est pas gardée. Elle sera perdue.", { poidsLu: poidsLu(poids) }) : null;
  };
  const remplacer = () =>
    pendant(async () => {
      setQuestion(null);
      const [chemin, retouches, base] = [props.chemin, ecrite(), infos()!.empreinte];
      const ancien = await fichiers.octets(chemin);
      let { empreinte } = await api.enregistrer({ chemin, operations: aEnvoyer(retouches), vers: chemin, base });
      sync.edit((d) => S.ecrireEtatCarte(d, id, "operations", null), tr("image remplacée"));
      // Annuler rend aussi l'ancien fichier : les retouches ne s'appliquent pas deux fois.
      let neuf: Blob | undefined;
      sync.undo.joindre(
        (annuler) =>
          void (async () => {
            if (annuler) neuf = await fichiers.octets(chemin);
            ({ empreinte } = await fichiers.remplacer(chemin, annuler ? ancien : neuf!, empreinte));
            if (!parti) await lire();
          })().catch(echouer),
      );
      await lire();
      dire(tr("Image remplacée."), { libelle: tr("Annuler||un geste"), agir: () => void sync.undo.undo() });
    });
  const revenir = () => {
    passer(avant()!, null, tr("retour à l'image d'avant"));
    dire(tr("C'est l'image d'avant. L'autre est toujours dans le projet."), { libelle: tr("Annuler||un geste"), agir: () => void sync.undo.undo() });
  };

  // ---- Un modèle, un script ----------------------------------------------------------------

  const [consigne, setConsigne] = createSignal("");
  const [langage, setLangage] = createSignal<Langage>("sh");
  const [scripts, setScripts] = createSignal<Scripts>({ sh: "", python: "" });
  /** Un travail part du fichier : les retouches en cours s'enregistrent d'abord. */
  const lancer = (faire: (chemin: string) => Promise<Travail>) =>
    pendant(async () => {
      const chemin = utiles().length > 0 ? await copier() : props.chemin;
      props.onTravail(await faire(chemin));
    });

  // ---- Comparer ------------------------------------------------------------------------------

  /** Ce à quoi se compare l'image montrée : le disque, ou l'image d'avant. */
  const reference = () => (utiles().length > 0 ? props.chemin : avant());
  const comparaison = createMemo(() => (props.compare() && reference() ? `${reference()} ${infos()?.empreinte} ${JSON.stringify(utiles())}` : null));

  const [barre, setBarre] = createSignal<HTMLElement>();
  /** Ce que la loupe et la comparaison de la carte Fichier lisent d'un fichier. */
  const f = {
    sync,
    id,
    get chemin() {
      return props.chemin;
    },
    api: {
      octets: async (chemin: string, source?: unknown) =>
        source ? fichiers.octets(reference() ?? chemin) : (await api.apercu(chemin, aEnvoyer(ecrite()), 2000)).image,
    },
    infos: () => ({ vue: "image", empreinte: "avant" }),
    source: () => ({ version: 0, cote: "avant" }),
    etroit: props.etroit,
    seule: props.seule,
    barre,
    gardee,
    garder: (plus: VueGardee) => {
      setGardee((g) => ({ ...g, ...plus }));
      garderVueFichier(sync.projectId, id, props.chemin, plus);
    },
    dire,
    echouer,
  } as unknown as ContexteFichier;

  const nomme = () => el()?.text.trim() === nomDe(props.chemin);
  const existe = () => infos()?.existe;
  /** Un logiciel d'images venu en plugin ouvre le même fichier (docs/plugins.md § 6). */
  const avec = creerOuvrirAvec(f, () => !props.seule() && !!existe(), avis.effacer);
  return (
    <>
      <header class="code-tete fichier-tete">
        <Show when={!nomme() || dossierDe(props.chemin)}>
          <span class="code-titre" title={props.chemin}>
            <Show when={!nomme()}>
              <strong>{nomDe(props.chemin)}</strong>
            </Show>
            <span class="muted small">{dossierDe(props.chemin)}</span>
          </span>
        </Show>
        <div class="fichier-outils" role="toolbar" aria-label={tr("Affichage de l'image")}>
          <span class="fichier-commandes" ref={setBarre} />
        </div>
        <span class="code-tete-gestes">
          <Show when={existe() && (reference() || props.compare())}>
            <button class="court" aria-pressed={props.compare()} onClick={() => props.setCompare(!props.compare())}>{tr("Comparer")}</button>
          </Show>
          <avec.Bouton />
          <MenuBouton icone="points" libelle={tr("Autres gestes sur cette image")} taille={16}>
            {(fermer) => (
              <>
                <Show when={!props.seule()}>
                  <Show when={existe()}>
                    <GesteMenu fermer={fermer} nom={tr("Enregistrer sous un autre nom…")} agir={() => setQuestion("nom")} />
                  </Show>
                  <Show when={avant()}>
                    <GesteMenu fermer={fermer} nom={tr("Revenir à l'image d'avant")} agir={revenir} />
                  </Show>
                  <GesteMenu fermer={fermer} nom={tr("Ouvrir dans la carte Fichier")} agir={() => liaisonDe(sync).enCarte(props.chemin)} />
                </Show>
                <Show when={existe()}>
                  <GesteMenu
                    fermer={fermer}
                    nom={utiles().length > 0 ? tr("Télécharger, sans les retouches") : tr("Télécharger")}
                    agir={() => Object.assign(document.createElement("a"), { href: fichiers.telechargement(props.chemin, null), download: nomDe(props.chemin) }).click()}
                  />
                </Show>
                <Show when={!props.seule()}>
                  <GesteMenu fermer={fermer} nom={tr("Choisir une autre image")} agir={props.onAutre} />
                  <GesteMenu fermer={fermer} nom={tr("Créer une autre image")} agir={props.onNouvelle} />
                </Show>
              </>
            )}
          </MenuBouton>
        </span>
      </header>
      <avec.Avis />
      <Show when={question() === "nom" && !props.seule()}>
        <SousUnNom depart={nomVoisin(props.chemin)} occupe={occupe()} onFermer={() => setQuestion(null)} onEnregistrer={(vers, q) => void enregistrerCopie(vers, q)} />
      </Show>
      <Show when={question() === "remplacer"}>
        <div class="code-avis attention" role="alertdialog" aria-label={tr("Remplacer l'image")}>
          <span>{sansRetour()}</span>
          <span class="code-avis-gestes">
            <button class="court" ref={(b) => onMount(() => b.focus({ preventScroll: true }))} onClick={() => setQuestion(null)}>{tr("Ne rien changer")}</button>
            <button class="court danger" onClick={() => void remplacer()}>{tr("Remplacer quand même")}</button>
          </span>
        </div>
      </Show>
      <Show when={refus() && montree()}>
        <p class="code-avis erreur" role="alert">
          <span>{tr("L'aperçu n'a pas suivi : {refus}", { refus: refus() })}</span>
        </p>
      </Show>
      <div class="image-corps">
        <div class="image-scene" aria-busy={calcule()}>
          <Switch fallback={<p class="code-attente">{tr("Chargement…")}</p>}>
            <Match when={infos() && !existe()}>
              <Rien icone="image" titre={tr("« {nomDe} » n'est pas là.", { nomDe: nomDe(props.chemin) })}>
                <p>{tr("La carte l'attend : elle s'affichera dès qu'elle existera.")}</p>
                <Show when={!props.seule()}>
                  <button class="court" onClick={props.onAutre}>{tr("Choisir une autre image")}</button>
                </Show>
              </Rien>
            </Match>
            <Match when={existe() && comparaison()} keyed>
              {(cle) => (
                <Suspense fallback={<p class="code-attente">{tr("Chargement…")}</p>}>
                  <Comparer f={f} empreinteDisque={cle} ancienne={utiles().length > 0 ? tr("Sans les retouches") : tr("Image d'avant")} />
                </Suspense>
              )}
            </Match>
            <Match when={montree()}>{(v) => <Loupe f={f} src={v().src} taille={v().taille} alt={nomDe(props.chemin)} dessus={<Dessus />} />}</Match>
            <Match when={erreur() ?? refus()}>
              {(e) => (
                <Echec
                  texte={e()}
                  onReessayer={() => {
                    setRefus(null);
                    if (demande()) demander(demande()!);
                    void lire();
                  }}
                />
              )}
            </Match>
          </Switch>
          <span class="image-calcul" classList={{ visible: calcule() }}>{tr("Calcul…")}</span>
        </div>
        <Show when={!props.seule() && existe() && !props.compare()}>
          <section class="image-panneau" aria-label={tr("Retoucher")}>
            <div class="image-onglets">
              <Segments libelle={tr("Façon de retoucher")} valeur={panneau()} options={PANNEAUX} onChange={setPanneau} />
            </div>
            {/* Un autre panneau se lit depuis son début. */}
            <div class="image-panneau-corps" ref={(e) => createEffect(on(panneau, () => (e.scrollTop = 0), { defer: true }))}>
              <Switch>
                <Match when={panneau() === "outils"}>
                  <Outils p={p} />
                </Match>
                <Match when={panneau() === "modele"}>
                  <PanneauModele
                    m={props.modeles}
                    consigne={consigne()}
                    setConsigne={setConsigne}
                    zone={zoneEnMain() ?? zoneModele()}
                    setZone={setZoneModele}
                    enCours={utiles().length > 0}
                    occupe={occupe()}
                    onModifier={(m) => void lancer((chemin) => api.modifier({ ...m, chemin, carte: id }))}
                  />
                </Match>
                <Match when={panneau() === "script"}>
                  <PanneauScript
                    langage={langage()}
                    setLangage={setLangage}
                    scripts={scripts()}
                    setScript={(l, t) => setScripts((s) => ({ ...s, [l]: t }))}
                    enCours={utiles().length > 0}
                    occupe={occupe()}
                    onLancer={(s) => void lancer((chemin) => api.script({ ...s, chemin, carte: id }))}
                  />
                </Match>
              </Switch>
            </div>
            <Show when={panneau() === "outils"}>
              <footer class="image-pied">
                <Bouton nom="annuler" libelle={tr("Annuler||un geste")} touche={touchesVues("annuler")} disabled={!sync.undo.canUndo()} onClick={() => sync.undo.undo()} />
                <Bouton nom="retablir" libelle={tr("Rétablir")} touche={touchesVues("retablir")} disabled={!sync.undo.canRedo()} onClick={() => sync.undo.redo()} />
                <span class="image-pied-fin">
                  <button
                    class="court"
                    disabled={utiles().length === 0 || occupe() || !seRemplace(props.chemin) || !infos()!.ecriture}
                    title={
                      !seRemplace(props.chemin)
                        ? tr("Binome lit ce format mais ne l'écrit pas : enregistre une copie.")
                        : infos()!.ecriture
                          ? tr("Écrire dans le fichier lui-même")
                          : tr("Ce fichier est en lecture seule : enregistre une copie.")
                    }
                    onClick={() => (sansRetour() ? setQuestion("remplacer") : void remplacer())}
                  >{tr("Remplacer")}</button>
                  <button class="court primary" disabled={utiles().length === 0 || occupe()} title={tr("Écrire à côté, sans toucher à cette image")} onClick={() => void enregistrerCopie()}>
                    {enregistre() ? tr("Un instant…") : tr("Enregistrer une copie")}
                  </button>
                </span>
              </footer>
            </Show>
          </section>
        </Show>
      </div>
    </>
  );
}

function SousUnNom(props: { depart: string; occupe: boolean; onFermer: () => void; onEnregistrer: (vers: string, qualite?: number) => void }) {
  const [vers, setVers] = createSignal(props.depart);
  const [qualite, setQualite] = createSignal(90);
  const [faute, setFaute] = createSignal<string | null>(null);
  let champ!: HTMLInputElement;
  onMount(() => champ.focus({ preventScroll: true }));
  return (
    <form
      class="code-saisie"
      aria-label={tr("Enregistrer sous un autre nom")}
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.preventDefault();
        props.onFermer();
      }}
      onSubmit={(e) => {
        e.preventDefault();
        const f = fauteNom(vers());
        setFaute(f);
        if (!f) props.onEnregistrer(vers().trim(), estJpeg(vers().trim()) ? qualite() : undefined);
      }}
    >
      <label>
        {tr("Nom du fichier (.png, .jpg ou .webp)")}
        <input ref={champ} class="mono" spellcheck={false} value={vers()} onInput={(e) => setVers(e.currentTarget.value)} />
      </label>
      <Show when={estJpeg(vers().trim())}>
        <label class="image-qualite">
          {tr("Qualité (1 à 100)")}
          <Nombre min={1} max={100} valeur={qualite()} onChange={setQualite} />
        </label>
      </Show>
      <button type="button" class="court" onClick={props.onFermer}>{tr("Annuler")}</button>
      <button type="submit" class="court primary" disabled={props.occupe}>{tr("Enregistrer")}</button>
      <Show when={faute()}>
        <p class="error small" role="alert">
          {faute()}
        </p>
      </Show>
    </form>
  );
}
