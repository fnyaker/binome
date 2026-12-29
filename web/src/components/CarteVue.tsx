// Une carte HTML/JS sur le canevas (docs/cartes.md § 2, 4, 6, 8, 11) : son
// cadre isolé sur l'origine des cartes, son pont, son chien de garde et les
// marques de son en-tête.

import { For, type JSX, Show, batch, createEffect, createMemo, createSignal, on, onCleanup, onMount } from "solid-js";

import { type ModeleInfo, api } from "../api";
import { type EtatBackend, backendEnDefaut, faireSigne, marqueBackend, suivreBackend } from "../backend";
import { type ReseauCarte, libelleReseau, manifesteDe } from "../cartes/droits";
import { creerGarde } from "../cartes/garde";
import { joignable, voisinage } from "../cartes/voisinage";
import { type ElementLu, type Hote, creerPontHote } from "../cartes/pont";
import { noterTravail } from "../cartes/travail";
import type { ErreurCarte } from "../cartes/pont-carte";
import { urlTunnel } from "../cartes/tunnels";
import { lancerDeCarte } from "../flux/lancer";
import { tr, trn } from "../langues/langue";
import { marqueModele } from "../modeles";
import { depuisCadre } from "../molette";
import { combinaisonsPour } from "../raccourcis";
import { OUVRIR_PLUGINS, type PluginDeCarte, direManquant, pluginsApi, signalerPlugins, surPlugins } from "../plugins";
import { type EtatRust, marqueRust, rechargeRust } from "../rust";
import * as S from "../schema";
import type { ProjectSync } from "../sync";
import { PROPRIETES as PROPRIETES_ACCENT } from "../theme/accent";
import ActionsCarte from "./ActionsCarte";
import BackendCarte from "./BackendCarte";
import RustCarte from "./RustCarte";
import "../plugins.css";

/** Le thème de l'interface, tel qu'une carte le reçoit. */
function themeCourant() {
  const racine = document.documentElement;
  const accent =
    racine.dataset.accent === "propre"
      ? Object.fromEntries(PROPRIETES_ACCENT.map((p) => [p, racine.style.getPropertyValue(p)]))
      : null;
  return { nom: racine.dataset.theme ?? "systeme", accent };
}

/** Ce qui recharge la carte : son code, son manifeste, ses droits au réseau et
 * le réseau des cartes de ses canevas. */
function cleDeChargement(sync: ProjectSync, id: string): string {
  const e = sync.state.elements[id];
  const modes = Object.values(sync.state.canvases).map((c) => c.cardNetwork ?? "");
  return JSON.stringify([
    e?.html,
    e?.css,
    e?.js,
    // Son module change sans elle : le moteur prévient quand il est prêt.
    !!e?.rust?.trim(),
    e?.manifeste,
    e?.parametres,
    e?.reseauAccorde,
    e?.reseauRefuse,
    modes,
  ]);
}

export function lireElement(sync: ProjectSync, id: string): ElementLu | null {
  const e = sync.state.elements[id];
  if (!e) return null;
  const lu: ElementLu = { id, sorte: e.kind, texte: e.text, x: e.x, y: e.y, largeur: e.w, hauteur: e.h };
  if (e.kind === "carte") lu.etat = e.etat ?? {};
  return lu;
}

export interface PropsCarte {
  sync: ProjectSync;
  id: string;
  onCode: () => void;
  /** Ouvre ses paramètres et son modèle (docs/modeles.md). */
  onReglages: () => void;
  modeles: ModeleInfo[];
  /** Son en-tête, autour de ses actions. */
  entete: (actions: JSX.Element) => JSX.Element;
  onSupprimer?: () => void;
  /** Trop étroite pour ses actions : elles passent dans un menu. */
  repliees?: boolean;
  /** La carte occupe tout le canevas (docs/cartes.md § 14). */
  agrandie?: boolean;
  onAgrandir?: () => void;
  onPleinEcran?: () => void;
  /** Échap pressé dans la carte : elle revient à sa taille. */
  onEchap?: () => void;
  /** Ctrl+Z pressé dans la carte, hors d'un champ. */
  onAnnuler?: (retablir: boolean) => void;
  /** Sa page est chargée. */
  onPret?: () => void;
}

export default function CarteVue(props: PropsCarte) {
  const { sync } = props;
  const el = () => sync.state.elements[props.id];
  const [adresse, setAdresse] = createSignal<string | null>(null);
  const [reseau, setReseau] = createSignal<ReseauCarte>({ sorte: "aucun", origines: [] });
  const [indisponible, setIndisponible] = createSignal<string | null>(null);
  const [plugin, setPlugin] = createSignal<PluginDeCarte | null>(null);
  const [fige, setFige] = createSignal(false);
  const [erreurs, setErreurs] = createSignal<ErreurCarte[]>([]);
  const [voirErreurs, setVoirErreurs] = createSignal(false);
  const [rust, setRust] = createSignal<EtatRust | null>(null);
  const [voirRust, setVoirRust] = createSignal(false);
  const [backend, setBackend] = createSignal<EtatBackend | null>(null);
  const [voirBackend, setVoirBackend] = createSignal(false);
  /** Elle garde un travail pas enregistré ; et elle devrait se recharger. */
  const [travail, setTravail] = createSignal(false);
  const [attendRecharge, setAttendRecharge] = createSignal(false);
  let cadre: HTMLIFrameElement | undefined;
  let chargements = 0;
  let pret = false;
  /** L'état du module Rust avec lequel la page s'est chargée. */
  let rustDeLaPage: EtatRust | null = null;

  const garde = creerGarde({
    maintenant: () => Date.now(),
    visible: () => document.visibilityState === "visible",
    figer: () => void soupconner(),
  });

  const demanderAdresse = (gels: number) =>
    api.carte.adresse(sync.projectId, props.id, location.host, document.documentElement.dataset.theme ?? null, gels);

  /** Elle ne bat plus : est-ce elle, ou une voisine du même processus ? */
  const membre = { id: props.id, recharger: () => void charger() };
  const soupconner = async () => {
    // Sans code, ou sans son plugin, il n'y a pas de cadre : personne ne bat.
    if (vide() || manquant()) return;
    const vus = [chargements, voisinage.gels(props.id)];
    const isolable = await demanderAdresse(1)
      .then((r) => joignable(r.adresse))
      .catch(() => false);
    // Rechargée entre-temps avec ses voisines.
    if (chargements !== vus[0] || voisinage.gels(props.id) !== vus[1]) return;
    if (isolable && !voisinage.geler(membre)) return;
    setFige(true);
    pont.nouveauChargement();
    hote.erreur({ message: tr("La carte ne répondait plus."), champ: "page" });
  };

  /** Le moteur range lui-même un refus du bus (champ bus) : l'en-tête le montre. */
  const refusDuBus = (e: Error): never => {
    setErreurs((l) => [...l, { message: e.message, champ: "bus" }]);
    throw e;
  };
  const hote: Hote = {
    manifeste: () => manifesteDe(el() ?? {}),
    relierTunnel: (nom) => new WebSocket(urlTunnel(sync.projectId, props.id, nom)),
    ecrireEtat: (cle, valeur) => sync.edit((d) => S.ecrireEtatCarte(d, props.id, cle, valeur), tr("état de la carte"), props.id),
    lireElement: (id) => lireElement(sync, id),
    reglages: () => props.onReglages(),
    taille: (largeur, hauteur) =>
      sync.edit((d) => S.resizeElement(d, props.id, largeur, hauteur), tr("taille de la carte"), props.id),
    modifier: (element, champs) => api.carte.modifier(sync.projectId, props.id, element, champs),
    demander: (question, agent) => api.carte.demander(sync.projectId, props.id, question, agent),
    retenir: (note) => api.carte.retenir(sync.projectId, props.id, note),
    lancerFlux: (nom, entree) => lancerDeCarte(sync, props.id, nom, entree),
    emettre: (sujet, donnees, portee) =>
      api.carte.emettre(sync.projectId, props.id, sujet, donnees, portee).catch(refusDuBus),
    ecouter: (sujet) => api.carte.ecouter(sync.projectId, props.id, sujet).catch(refusDuBus),
    historique: (sujet, nombre) => api.carte.historique(sync.projectId, props.id, sujet, nombre).catch(refusDuBus),
    // Sans réponse, ce n'est pas une faute de la carte : à elle d'en décider.
    appeler: (sujet, donnees, options) => api.carte.appeler(sync.projectId, props.id, sujet, donnees, options),
    // Comme une réponse absente, une erreur du back-end revient à la page.
    appelerBackend: (nom, donnees, delai) => api.carte.appelerBackend(sync.projectId, props.id, nom, donnees, delai),
    repondre: (appel, reponse) => api.carte.repondre(sync.projectId, props.id, appel, reponse).catch(refusDuBus),
    erreur: (e) => {
      setErreurs((l) => [...l, e]);
      api.carte.erreur(sync.projectId, props.id, e).catch(() => {});
    },
    fichiers: (op, q) => api.carte.fichiers(sync.projectId, props.id, op, q),
    ecrireFichier: (corps) => api.carte.ecrireFichier(sync.projectId, props.id, corps),
    deposerDocument: (contenu, nom, type) => api.carte.deposerDocument(sync.projectId, props.id, contenu, nom, type),
    urlDocument: (reference) => api.carte.urlDocument(sync.projectId, props.id, reference),
    travail: (enCours) => {
      if (pret) noter(enCours);
    },
    echap: () => props.onEchap?.(),
    molette: ({ x, y, ...m }) => {
      if (!cadre) return;
      const ou = depuisCadre({ x, y }, cadre.getBoundingClientRect(), cadre.offsetWidth);
      cadre.dispatchEvent(new CustomEvent("molette-carte", { bubbles: true, detail: { ...m, ...ou } }));
    },
    annuler: (retablir) => props.onAnnuler?.(retablir),
    battement: () => garde.battement(),
    pret: () => {
      pret = true;
      garde.battement();
      pont.envoyerEtat(el()?.etat ?? {});
      pont.envoyerTheme(themeCourant());
      pont.envoyerTouches(touchesDuProjet());
      props.onPret?.();
    },
  };
  /** Pour annuler depuis la carte, dont les touches n'arrivent pas ici. */
  const touchesDuProjet = () => ({ annuler: combinaisonsPour("annuler"), retablir: combinaisonsPour("retablir") });
  createEffect(() => {
    const t = touchesDuProjet();
    if (pret) pont.envoyerTouches(t);
  });
  const pont = creerPontHote(hote, () => cadre?.contentWindow ?? null);

  /** (Re)charge la page de la carte depuis le moteur. */
  let attente: ReturnType<typeof setTimeout> | undefined;
  const charger = async (essais = 4) => {
    pret = false;
    setAttendRecharge(false);
    noter(false);
    try {
      const r = await demanderAdresse(voisinage.gels(props.id));
      chargements += 1;
      rustDeLaPage = r.rust;
      voisinage.charger(membre);
      pont.nouveauChargement();
      garde.charger(chargements === 1, r.plugin != null);
      // Ensemble : sans quoi une carte figée reparaît d'abord à son ancienne
      // adresse, dans le processus qu'elle bloque.
      batch(() => {
        setReseau(r.reseau);
        setRust(r.rust);
        setPlugin(r.plugin);
        setIndisponible(null);
        setFige(false);
        // Vide ou sans son plugin, elle n'a pas de cadre : sa page ne se chargera qu'une fois.
        setAdresse(vide() || manquant() ? null : `${r.adresse}${r.adresse.includes("?") ? "&" : "?"}v=${chargements}`);
      });
    } catch (e) {
      // Une carte neuve (posée, collée, rétablie) peut n'être pas encore arrivée au moteur.
      if (essais > 0) attente = setTimeout(() => void charger(essais - 1), 250);
      else {
        setIndisponible((e as Error).message);
        pont.nouveauChargement();
      }
    }
  };
  const recharger = () => {
    setErreurs([]);
    void charger();
  };
  /** La carte a changé : elle se recharge, sauf si son travail s'y perdrait. */
  const rechargerSiLibre = () => (travail() ? setAttendRecharge(true) : recharger());
  function noter(enCours: boolean) {
    setTravail(enCours);
    noterTravail(props.id, enCours);
    if (!enCours && attendRecharge()) recharger();
  }

  // Son plugin a changé d'état, ici ou dans les réglages ; un autre ne la regarde pas.
  const suivrePlugin = async () => {
    const avant = plugin();
    if (!avant) return;
    const { plugin: p } = await demanderAdresse(voisinage.gels(props.id)).catch(() => ({ plugin: null }));
    if (p?.etat !== avant.etat) rechargerSiLibre();
  };
  onCleanup(surPlugins(() => void suivrePlugin()));
  const [allumage, setAllumage] = createSignal<string | null>(null);
  const allumer = async (nom: string) => {
    setAllumage(null);
    try {
      await pluginsApi.regler(sync.projectId, nom, { allume: true });
      signalerPlugins();
    } catch (e) {
      setAllumage((e as Error).message);
    }
  };

  // Le code change : les erreurs passées ne comptent plus, la carte se
  // recharge après 300 ms de calme.
  createEffect(
    on(
      () => cleDeChargement(sync, props.id),
      (_, avant) => {
        if (avant === undefined) return void charger();
        setErreurs([]);
        clearTimeout(attente);
        attente = setTimeout(rechargerSiLibre, 300);
      },
    ),
  );
  // L'état change : la carte le reçoit sans se recharger.
  createEffect(
    on(
      () => JSON.stringify(el()?.etat ?? {}),
      () => pret && pont.envoyerEtat(el()?.etat ?? {}),
    ),
  );

  // Le bus : le moteur a routé l'événement ; la carte le reçoit si elle en est.
  const finBus = sync.surBus((m) => {
    if (pret && m.cartes.includes(props.id)) pont.envoyerBus(m.evenement);
  });
  // Les fichiers lus par la carte ont changé sur le disque : elle filtre
  // elle-même selon ses abonnements.
  const finFichiers = sync.surFichiers((changements) => {
    const miens = changements.find((c) => c.carte === props.id);
    if (pret && miens) pont.envoyerFichiers(miens.chemins);
  });
  let attenteRust: ReturnType<typeof setTimeout> | undefined;
  const finRust = sync.surRust((carte, etat) => {
    if (carte !== props.id) return;
    setRust(etat);
    // On regarde après : la page se charge peut-être déjà avec ce module.
    clearTimeout(attenteRust);
    attenteRust = setTimeout(() => rechargeRust(etat, rustDeLaPage) && rechargerSiLibre(), 300);
  });
  // Une carte affichée garde son back-end en marche.
  const aUnBackend = createMemo(() => !!(el()?.manifeste as { backend?: unknown } | undefined)?.backend);
  const suivi = suivreBackend(setBackend);
  createEffect(() => {
    if (!aUnBackend()) return void setBackend(null);
    const signe = () =>
      void suivi.reponse(api.carte.gesteBackend(sync.projectId, props.id, "vue"));
    onCleanup(faireSigne(signe, () => document.visibilityState === "visible"));
  });
  const finBackend = sync.surBackend((carte, etat) => carte === props.id && suivi.message(etat));
  const surMessage = (e: MessageEvent) => pont.recevoir(e);
  const surTheme = new MutationObserver(() => pret && pont.envoyerTheme(themeCourant()));
  const verification = setInterval(() => garde.verifier(), 1000);
  onMount(() => {
    window.addEventListener("message", surMessage);
    surTheme.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme", "style", "data-accent"],
    });
  });
  onCleanup(() => {
    window.removeEventListener("message", surMessage);
    pont.fermer();
    finBus();
    finFichiers();
    finRust();
    finBackend();
    surTheme.disconnect();
    clearInterval(verification);
    clearTimeout(attente);
    clearTimeout(attenteRust);
    garde.arreter();
    voisinage.sortir(membre);
    noterTravail(props.id, false);
  });

  const marqueReseau = () => libelleReseau(reseau());
  const couleurs = () => el()?.couleursPropres ?? [];
  const accorder = () => sync.edit((d) => S.accorderReseau(d, props.id, reseau().origines), tr("réseau accordé"));

  const demandeReseau = () => reseau().sorte === "demande" || reseau().sorte === "refuse";
  const marque = () => marqueModele(el()?.modele, props.modeles);
  /** Pas encore de code : la carte dit quoi faire au lieu d'un cadre blanc. */
  const vide = () => (["html", "css", "js"] as const).every((c) => !el()?.[c]?.trim());

  /** Son plugin, s'il l'empêche de se montrer. */
  const manquant = () => {
    const p = plugin();
    return p && p.etat !== "pret" ? { nom: p.nom, etat: p.etat } : null;
  };
  const Manquant = (p: { nom: string; etat: Exclude<PluginDeCarte["etat"], "pret"> }) => (
    <div class="carte-figee carte-manque" role="group" aria-label={tr("Plugin manquant")}>
      <p>
        <strong>{tr("Plugin manquant : {nom}", { nom: p.nom })}</strong>
      </p>
      <p class="small">{direManquant(p.etat)}</p>
      <Show
        when={p.etat === "eteint"}
        fallback={<button onClick={() => window.dispatchEvent(new Event(OUVRIR_PLUGINS))}>{tr("Voir les plugins du projet")}</button>}
      >
        <button onClick={() => void allumer(p.nom)}>{tr("Allumer dans ce projet")}</button>
      </Show>
      <Show when={allumage()}>
        <p class="error small" role="alert">
          {allumage()}
        </p>
      </Show>
    </div>
  );

  /** Vide, figée, ou sans adresse : à la place de sa page. */
  const AutreEtat = () => (
    <div class="carte-figee">
      <Show
        when={fige() || indisponible()}
        fallback={
          <>
            <p>{tr("Cette carte est vide. Écris son code, ou choisis-la et demande à un agent de la construire.")}</p>
            <button onClick={props.onCode}>{tr("Écrire son code")}</button>
          </>
        }
      >
        <p>{indisponible() ?? tr("Carte figée : elle ne répondait plus.")}</p>
        <button onClick={recharger}>{tr("Recharger")}</button>
      </Show>
    </div>
  );

  return (
    <>
      {props.entete(
        <ActionsCarte
          onReglages={props.onReglages}
          onCode={props.onCode}
          onRecharger={recharger}
          agrandie={props.agrandie}
          onAgrandir={props.onAgrandir}
          onPleinEcran={props.onPleinEcran}
          onSupprimer={props.onSupprimer}
          repliees={props.repliees}
        />,
      )}
      <div class="carte-corps">
        <Show when={marqueReseau() || demandeReseau() || couleurs().length > 0 || marque() || marqueRust(rust()) || marqueBackend(backend()) || erreurs().length > 0}>
          <div class="carte-marques">
            <Show when={marqueReseau()}>
              <span class="carte-marque" title={reseau().origines.join(", ")}>
                {marqueReseau()}
              </span>
            </Show>
            <Show when={demandeReseau()}>
              <button class="carte-marque" onClick={accorder}>{tr("Autoriser le réseau")}</button>
            </Show>
            <Show when={couleurs().length > 0}>
              <span class="carte-marque attention" title={tr("Couleurs écrites en dur : {couleurs}", { couleurs: couleurs().join(", ") })}>{tr("Couleurs propres")}</span>
            </Show>
            <Show when={marque()}>
              <button class="carte-marque" onClick={props.onReglages}>
                {marque()}
              </button>
            </Show>
            <Show when={marqueRust(rust())}>
              {(texte) => (
                <button
                  class="carte-marque"
                  classList={{ danger: rust()!.phase !== "compile" }}
                  aria-expanded={voirRust() ? "true" : "false"}
                  onClick={() => setVoirRust(!voirRust())}
                >
                  {texte()}
                </button>
              )}
            </Show>
            <Show when={marqueBackend(backend())}>
              {(texte) => (
                <button
                  class="carte-marque"
                  classList={{ danger: backendEnDefaut(backend()!) }}
                  aria-expanded={voirBackend() ? "true" : "false"}
                  onClick={() => setVoirBackend(!voirBackend())}
                >
                  {texte()}
                </button>
              )}
            </Show>
            <Show when={erreurs().length > 0}>
              <button
                class="carte-marque danger"
                aria-expanded={voirErreurs() ? "true" : "false"}
                onClick={() => setVoirErreurs(!voirErreurs())}
              >
                {trn(erreurs().length, "{n} erreur", "{n} erreurs")}
              </button>
            </Show>
          </div>
        </Show>
        <Show when={attendRecharge()}>
          <div class="carte-marques" role="status">
            <span class="small">{tr("Cette carte a changé. La recharger perd ce que tu n'y as pas enregistré.")}</span>
            <button class="court" onClick={recharger}>
              {tr("Recharger quand même")}
            </button>
          </div>
        </Show>
        <Show when={voirRust() && marqueRust(rust())}>
          <RustCarte class="carte-erreurs" projet={sync.projectId} carte={props.id} etat={rust()!} onCode={props.onCode} />
        </Show>
        <Show when={voirBackend() && marqueBackend(backend())}>
          <BackendCarte class="carte-erreurs" projet={sync.projectId} carte={props.id} etat={backend()!} onCode={props.onCode} />
        </Show>
        <Show when={voirErreurs() && erreurs().length > 0}>
          <ul class="carte-erreurs" role="list">
            <For each={erreurs()}>
              {(e) => (
                <li class="mono small">
                  {e.ligne
                    ? tr("{champ} ligne {ligne} : {message}", { champ: e.champ, ligne: e.ligne, message: e.message })
                    : tr("{champ} : {message}", { champ: e.champ, message: e.message })}
                </li>
              )}
            </For>
          </ul>
        </Show>
        <Show
          when={!fige() && !indisponible() && !vide() && !manquant()}
          fallback={
            <Show when={!indisponible() && !vide() && manquant()} fallback={AutreEtat()}>
              {(m) => <Manquant {...m()} />}
            </Show>
          }
        >
          {/* Un cadre neuf à chaque chargement : changer l'adresse du même ajouterait
              une étape à l'historique, et « retour » déferait le rechargement. */}
          <Show when={adresse()} keyed>
            {(src) => (
              <iframe
                ref={cadre}
                class="carte-cadre"
                title={el()?.text || tr("Carte")}
                sandbox="allow-scripts allow-forms"
                referrerpolicy="no-referrer"
                src={src}
              />
            )}
          </Show>
        </Show>
      </div>
    </>
  );
}
