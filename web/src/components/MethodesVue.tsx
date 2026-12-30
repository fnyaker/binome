// La carte Méthodes (docs/methodes.md § 6) : la liste, puis une méthode à lire,
// à changer, à relire quand elle vient d'ailleurs.

import { type JSX, Match, Show, Switch, createEffect, createSignal, on, onCleanup, onMount } from "solid-js";

import {
  type EtatMethodes,
  type Methode,
  type MethodeEntiere,
  NEUVE,
  type VueMethodes,
  brouillonNeuf,
  cleDe,
  garderVueMethodes,
  parCle,
  vueMethodesGardee,
} from "../methodes";
import { methodesApi } from "../methodesApi";
import type { ProjectSync } from "../sync";
import ActionsCarte from "./ActionsCarte";
import { Echec } from "./CodeDifference";
import { AvisCarte, creerAvis, retenirMolette, retenirTouche } from "./avisCarte";
import Detail from "./methodes/Detail";
import Editeur from "./methodes/Editeur";
import Liste from "./methodes/Liste";
import "../code.css";
import "../fichier.css";
import "../methodes.css";
import { tr } from "../langues/langue";

/** L'attente avant de redemander où en est l'installation du modèle de sens. */
const RELIRE_MS = 2_000;

export default function MethodesVue(props: {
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
  const { sync } = props;
  const api = methodesApi(sync.projectId);
  const avis = creerAvis();
  const seule = () => sync.readOnly();
  const [vue, setVue] = createSignal<VueMethodes>(vueMethodesGardee(sync.projectId, props.id));
  const changer = (plus: Partial<VueMethodes>) => {
    setVue((v) => ({ ...v, ...plus }));
    garderVueMethodes(sync.projectId, props.id, vue());
  };

  // ---- L'état, tel que le moteur l'annonce ---------------------------------------

  const [etat, setEtat] = createSignal<EtatMethodes | null>(null);
  const [panne, setPanne] = createSignal<string | null>(null);
  /** Monte à chaque annonce : la méthode ouverte se relit aussi. */
  const [annonce, setAnnonce] = createSignal(0);
  let demande = 0;
  const poser = (e: EtatMethodes) => {
    demande++;
    setPanne(null);
    setEtat(e);
  };
  const lireEtat = async () => {
    const n = ++demande;
    setPanne(null);
    try {
      const e = await api.etat();
      if (n === demande) poser(e);
    } catch (e) {
      if (n === demande) setPanne((e as Error).message);
    }
  };
  const relire = () => {
    setAnnonce((n) => n + 1);
    void lireEtat();
  };
  // Relu aussi au retour d'une coupure : ce qui a changé n'a pas été annoncé.
  createEffect(on(sync.status, (s) => s === "online" && relire()));
  onCleanup(sync.surMethodes(relire));
  createEffect(() => {
    if (etat()?.sens !== "installation" || sync.status() !== "online") return;
    const t = setTimeout(() => void lireEtat(), RELIRE_MS);
    onCleanup(() => clearTimeout(t));
  });

  // ---- Ce qu'on en fait ------------------------------------------------------------

  /** Un refus se dit ; dans tous les cas, l'écran reprend ce que le moteur a. */
  const faire = async (f: () => Promise<unknown>) => {
    avis.effacer();
    try {
      await f();
    } catch (e) {
      avis.echouer(e);
    }
    relire();
  };
  const ouvrir = (cle: string, edition = false) => {
    avis.effacer();
    changer({ ouverte: cle, edition });
  };
  const fermer = () => changer({ ouverte: null, edition: false });
  const remettre = (m: Pick<Methode, "source" | "nom">, version: string) =>
    faire(async () => {
      await api.remettre(m.source, m.nom, version);
      changer({ ouverte: cleDe(m), edition: false });
    });
  const retirer = (m: Methode) =>
    faire(async () => {
      const { version } = await api.retirer(m.source, m.nom);
      fermer();
      avis.dire(tr("« {nom} » est retirée.", { nom: m.nom }), { libelle: tr("Annuler||un geste"), agir: () => void remettre(m, version.id) });
    });
  const enregistree = (m: MethodeEntiere) => {
    ouvrir(cleDe(m));
    // La version d'avant ; une neuve n'en a pas.
    const avant = m.versions[0];
    avis.dire(tr("« {nom} » est enregistrée.", { nom: m.nom }), avant && { libelle: tr("Annuler||un geste"), agir: () => void remettre(m, avant.id) });
    relire();
  };

  const voir = (m: MethodeEntiere) => {
    ouvrir(cleDe(m));
    relire();
  };

  let corps!: HTMLDivElement;
  onMount(() => {
    corps.addEventListener("keydown", retenirTouche);
    corps.addEventListener("wheel", retenirMolette, { passive: true });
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
      <div class="carte-corps code methodes" ref={corps}>
        <AvisCarte a={avis} />
        <Show
          when={etat()}
          fallback={
            <Show when={panne()} fallback={<p class="code-attente">{tr("Chargement…")}</p>}>
              {(p) => <Echec texte={p()} onReessayer={() => void lireEtat()} />}
            </Show>
          }
        >
          {(e) => (
            <Switch fallback={<Liste sync={sync} etat={e()} q={vue().q} onQ={(q) => changer({ q })} onOuvrir={ouvrir} onRemettre={(m, v) => void remettre(m, v)} />}>
              <Match when={vue().ouverte === NEUVE && !seule()}>
                <Editeur
                  api={api}
                  projet={sync.projectId}
                  cle={NEUVE}
                  depart={brouillonNeuf()}
                  etat={e()}
                  onEnregistree={enregistree}
                  onVoir={voir}
                  onAbandon={fermer}
                />
              </Match>
              {/* Une autre méthode ouverte repart de zéro. */}
              <Match when={parCle(vue().ouverte ?? "") && vue().ouverte} keyed>
                {(cle) => (
                  <Detail
                    sync={sync}
                    api={api}
                    cle={cle}
                    etat={e()}
                    annonce={annonce()}
                    edition={vue().edition && !seule()}
                    onEdition={(edition) => {
                      if (edition) avis.effacer();
                      changer({ edition });
                    }}
                    onRetour={fermer}
                    onOuvrir={ouvrir}
                    onEnregistree={enregistree}
                    onVoir={voir}
                    faire={faire}
                    onRetirer={(m) => void retirer(m)}
                    onRemettre={(m, v) => void remettre(m, v)}
                  />
                )}
              </Match>
            </Switch>
          )}
        </Show>
      </div>
    </>
  );
}
