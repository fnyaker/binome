// La carte Image (docs/images.md) : créer une image, ou en retoucher une du
// projet, par des outils exacts, un modèle d'images ou un script.

import { type JSX, Match, Show, Switch, createEffect, createMemo, createSignal, on, onCleanup, onMount } from "solid-js";

import { nomDe } from "../code";
import { codeApi } from "../codeApi";
import { cheminFichier } from "../fichier";
import { fichierApi } from "../fichierApi";
import { type ModelePret, type Travail, dureeDe, echecDe, recevoirTravail, relireTravaux, titreImage, travailDe } from "../image";
import { MODELES_CHANGES, imageApi, modelesImage } from "../imageApi";
import { liaisonDe } from "../liaisonCode";
import * as S from "../schema";
import type { ProjectSync } from "../sync";
import ActionsCarte from "./ActionsCarte";
import Icone from "./Icone";
import { AvisCarte, creerAvis, retenirMolette, retenirTouche } from "./avisCarte";
import Choisir from "./fichier/Choisir";
import { Rien } from "./fichier/Outils";
import { Creer, type Modeles } from "./image/Modele";
import Retouche from "./image/Retouche";
import "../code.css";
import "../fichier.css";
import "../image.css";
import { tr } from "../langues/langue";

/** En deçà, le panneau passe sous l'image. */
const ETROITE_PX = 600;

/** Les modèles réglés, relus quand les Réglages les changent. */
function creerModeles(regler: (reglage: string) => void): Modeles {
  const [liste, setListe] = createSignal<ModelePret[] | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [choisi, choisir] = createSignal<string | null>(null);
  const relire = async () => {
    try {
      setListe(await modelesImage.liste());
      setErreur(null);
    } catch (e) {
      setErreur((e as Error).message);
    }
  };
  onMount(() => {
    void relire();
    window.addEventListener(MODELES_CHANGES, relire);
    onCleanup(() => window.removeEventListener(MODELES_CHANGES, relire));
  });
  return { liste, erreur, relire: () => void relire(), choisi, choisir, regler };
}

export default function ImageVue(props: {
  sync: ProjectSync;
  id: string;
  onReglages: () => void;
  /** Comme pour les autres cartes : voir CarteVue. */
  entete: (actions: JSX.Element) => JSX.Element;
  onSupprimer?: () => void;
  repliees?: boolean;
  agrandie?: boolean;
  onAgrandir?: () => void;
  onPleinEcran?: () => void;
}) {
  const { sync, id } = props;
  const api = imageApi(sync.projectId);
  const code = codeApi(sync.projectId);
  const fichiers = fichierApi(sync.projectId);
  const avis = creerAvis();
  const liaison = liaisonDe(sync);
  const modeles = creerModeles((r) => liaison.reglerApplication(r));
  const el = () => sync.state.elements[id];
  const chemin = createMemo(() => el() && cheminFichier(el()));
  /** Regarder, oui ; changer, non. */
  const seule = () => sync.readOnly() || liaison.archive();
  const [compare, setCompare] = createSignal(false);
  /** À la place de l'image : en choisir une autre, ou en créer une. */
  const [ailleurs, setAilleurs] = createSignal<"choisir" | "creer" | null>(null);
  const [description, setDescription] = createSignal("");
  createEffect(on(chemin, () => setAilleurs(null), { defer: true }));
  const choisir = (vers: string) => {
    setAilleurs(null);
    if (vers === chemin()) return;
    const titre = titreImage(el().text, chemin(), vers);
    sync.edit((d) => {
      S.choisirFichier(d, id, vers, titre);
      S.ecrireEtatCarte(d, id, "operations", null);
      S.ecrireEtatCarte(d, id, "avant", null);
    }, tr("image choisie"));
  };

  // ---- Les travaux : ils continuent page fermée ------------------------------------------

  const [travaux, setTravaux] = createSignal<Travail[]>([]);
  /** Arrêtés ou oubliés d'ici : une étape en retard ne les ramène pas. */
  const oublies = new Set<string>();
  const recevoir = (t: Travail) => {
    if (!oublies.has(t.id)) setTravaux((l) => recevoirTravail(l, t));
  };
  const lireTravaux = async () => {
    try {
      const relue = await api.travaux();
      setTravaux((l) => relireTravaux(l, relue).filter((t) => !oublies.has(t.id)));
    } catch (e) {
      avis.echouer(e);
    }
  };
  // À l'ouverture, et après une coupure : rien n'a été annoncé entre-temps.
  createEffect(on(sync.status, (s) => s === "online" && void lireTravaux()));
  onCleanup(
    sync.surTravail((t) => {
      recevoir(t);
      if (t.carte !== id || t.etat !== "fini" || !t.chemin || oublies.has(t.id)) return;
      if (t.quoi === "creer") return avis.dire(tr("Image créée : {chemin}.", { chemin: t.chemin }));
      avis.dire(tr("C'est fait : {nomDe}. L'image d'avant n'a pas changé.", { nomDe: nomDe(t.chemin) }), { libelle: tr("Comparer"), agir: () => setCompare(true) });
    }),
  );
  const travail = createMemo(() => travailDe(travaux(), id));
  const occupe = () => travail()?.etat === "encours" || envoi();
  const oublier = async (t: Travail) => {
    oublies.add(t.id);
    setTravaux((l) => l.filter((x) => x.id !== t.id));
    try {
      await api.arreter(t.id);
      if (t.etat === "encours") avis.dire(tr("Arrêté. Rien n'a été écrit."));
    } catch (e) {
      oublies.delete(t.id);
      avis.echouer(e);
      void lireTravaux();
    }
  };
  const [envoi, setEnvoi] = createSignal(false);
  const creer = async (c: Omit<Parameters<typeof api.creer>[0], "carte">) => {
    setEnvoi(true);
    avis.reessayer();
    try {
      recevoir(await api.creer({ ...c, carte: id }));
    } catch (e) {
      avis.echouer(e);
    }
    setEnvoi(false);
  };

  const [largeur, setLargeur] = createSignal(0);
  const etroit = () => largeur() > 0 && largeur() < ETROITE_PX;
  let corps!: HTMLDivElement;
  const mesure = new ResizeObserver(([e]) => setLargeur(e.contentRect.width));
  onMount(() => mesure.observe(corps));
  onCleanup(() => mesure.disconnect());

  const annuler = () => (chemin() ? () => setAilleurs(null) : undefined);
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
        class="carte-corps code fichier image"
        classList={{ etroit: etroit() }}
        ref={(e) => {
          corps = e;
          e.addEventListener("keydown", retenirTouche);
          e.addEventListener("wheel", retenirMolette, { passive: true });
        }}
      >
        <Show when={travail()}>
          {(t) => <EtatTravail t={t()} seule={seule()} onOublier={() => void oublier(t())} />}
        </Show>
        <AvisCarte a={avis} />
        <Switch>
          <Match when={seule() && !chemin()}>
            <Rien icone="image" titre={tr("Cette carte n'a pas d'image.")}>
              <p>{tr("Ce projet se regarde sans se changer : personne ne peut en créer ni en choisir une d'ici.")}</p>
            </Rien>
          </Match>
          <Match when={!seule() && ailleurs() === "choisir"}>
            <Choisir sync={sync} code={code} api={fichiers} images onChoisir={choisir} onRetour={() => setAilleurs(null)} />
          </Match>
          <Match when={!chemin() || (!seule() && ailleurs() === "creer")}>
            <div class="image-accueil">
              <section aria-labelledby={`creer-${id}`}>
                <h3 id={`creer-${id}`}>{tr("Créer une image")}</h3>
                <Creer m={modeles} description={description()} setDescription={setDescription} occupe={occupe()} onCreer={(c) => void creer(c)} />
              </section>
              <section aria-labelledby={`choisir-${id}`}>
                <h3 id={`choisir-${id}`}>{tr("Retoucher une image du projet")}</h3>
                <p class="image-aide">{tr("Recadrer, régler la lumière, effacer un fond… avec des outils exacts, sans modèle.")}</p>
                <span class="image-ligne debut">
                  <button class="court" onClick={() => setAilleurs("choisir")}>
                    <Icone nom="recherche" taille={14} />
                    {tr("Choisir une image")}
                  </button>
                  <Show when={annuler()}>
                    {(a) => (
                      <button class="court" onClick={() => a()()}>{tr("Annuler")}</button>
                    )}
                  </Show>
                </span>
              </section>
            </div>
          </Match>
          <Match when={chemin()}>
            {(c) => (
              <Retouche
                sync={sync}
                id={id}
                chemin={c()}
                api={api}
                fichiers={fichiers}
                avis={avis}
                modeles={modeles}
                etroit={etroit}
                seule={seule}
                occupe={occupe}
                compare={compare}
                setCompare={setCompare}
                onTravail={recevoir}
                onAutre={() => setAilleurs("choisir")}
                onNouvelle={() => setAilleurs("creer")}
              />
            )}
          </Match>
        </Switch>
      </div>
    </>
  );
}

/** Le travail en cours et de quoi l'arrêter, ou pourquoi il a échoué. */
function EtatTravail(props: { t: Travail; seule: boolean; onOublier: () => void }) {
  const [maintenant, setMaintenant] = createSignal(Date.now());
  const battre = setInterval(() => setMaintenant(Date.now()), 1000);
  onCleanup(() => clearInterval(battre));
  return (
    <Show
      when={props.t.etat === "encours"}
      fallback={
        <p class="code-avis erreur" role="alert">
          <span>
            <strong>{echecDe(props.t)}.</strong> {props.t.raison}
          </span>
          <Show when={!props.seule}>
            <button class="icon" aria-label={tr("Fermer l'avis")} onClick={props.onOublier}>
              <Icone nom="fermer" taille={14} />
            </button>
          </Show>
        </p>
      }
    >
      <div class="code-avis image-travail">
        <span role="status">{props.t.etape}</span>
        <span class="mono muted" aria-hidden="true">
          {dureeDe(props.t.depuis, maintenant())}
        </span>
        <Show when={!props.seule}>
          <button class="court" onClick={props.onOublier}>{tr("Arrêter")}</button>
        </Show>
      </div>
    </Show>
  );
}
