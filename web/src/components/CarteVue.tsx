// Une carte HTML/JS sur le canevas (docs/cartes.md § 2, 4, 6, 8, 11) : son
// cadre isolé sur l'origine des cartes, son pont, son chien de garde et les
// marques de son en-tête.

import { For, Show, batch, createEffect, createSignal, on, onCleanup, onMount } from "solid-js";

import { type ModeleInfo, api } from "../api";
import { type ReseauCarte, libelleReseau, manifesteDe } from "../cartes/droits";
import { creerGarde } from "../cartes/garde";
import { joignable, voisinage } from "../cartes/voisinage";
import { type ElementLu, type Hote, creerPontHote } from "../cartes/pont";
import type { ErreurCarte } from "../cartes/pont-carte";
import { marqueModele } from "../modeles";
import * as S from "../schema";
import type { ProjectSync } from "../sync";
import { PROPRIETES as PROPRIETES_ACCENT } from "../theme/accent";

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
  return JSON.stringify([e?.html, e?.css, e?.js, e?.manifeste, e?.parametres, e?.reseauAccorde, e?.reseauRefuse, modes]);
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
  /** La carte occupe tout le canevas (docs/cartes.md § 14). */
  agrandie?: boolean;
  onAgrandir?: () => void;
  onPleinEcran?: () => void;
  /** Échap pressé dans la carte : elle revient à sa taille. */
  onEchap?: () => void;
  /** Ctrl+Z pressé dans la carte, hors d'un champ. */
  onAnnuler?: (retablir: boolean) => void;
}

export default function CarteVue(props: PropsCarte) {
  const { sync } = props;
  const el = () => sync.state.elements[props.id];
  const [adresse, setAdresse] = createSignal<string | null>(null);
  const [reseau, setReseau] = createSignal<ReseauCarte>({ sorte: "aucun", origines: [] });
  const [indisponible, setIndisponible] = createSignal<string | null>(null);
  const [fige, setFige] = createSignal(false);
  const [erreurs, setErreurs] = createSignal<ErreurCarte[]>([]);
  const [voirErreurs, setVoirErreurs] = createSignal(false);
  let cadre: HTMLIFrameElement | undefined;
  let chargements = 0;
  let pret = false;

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
    // Sans code, il n'y a pas de cadre : personne ne bat.
    if (vide()) return;
    const vus = [chargements, voisinage.gels(props.id)];
    const isolable = await demanderAdresse(1)
      .then((r) => joignable(r.adresse))
      .catch(() => false);
    // Rechargée entre-temps avec ses voisines.
    if (chargements !== vus[0] || voisinage.gels(props.id) !== vus[1]) return;
    if (isolable && !voisinage.geler(membre)) return;
    setFige(true);
    hote.erreur({ message: "La carte ne répondait plus.", champ: "page" });
  };

  const hote: Hote = {
    manifeste: () => manifesteDe(el() ?? {}),
    ecrireEtat: (cle, valeur) => sync.edit((d) => S.ecrireEtatCarte(d, props.id, cle, valeur), "état de la carte"),
    lireElement: (id) => lireElement(sync, id),
    taille: (largeur, hauteur) => sync.edit((d) => S.resizeElement(d, props.id, largeur, hauteur), "taille de la carte"),
    modifier: (element, champs) => api.carte.modifier(sync.projectId, props.id, element, champs),
    demander: (question, agent) => api.carte.demander(sync.projectId, props.id, question, agent),
    // Le moteur range lui-même un refus du bus (champ bus) : l'en-tête le montre.
    emettre: (sujet, donnees, portee) =>
      api.carte.emettre(sync.projectId, props.id, sujet, donnees, portee).catch((e: Error) => {
        setErreurs((l) => [...l, { message: e.message, champ: "bus" }]);
        throw e;
      }),
    ecouter: (sujet) =>
      api.carte.ecouter(sync.projectId, props.id, sujet).catch((e: Error) => {
        setErreurs((l) => [...l, { message: e.message, champ: "bus" }]);
        throw e;
      }),
    erreur: (e) => {
      setErreurs((l) => [...l, e]);
      api.carte.erreur(sync.projectId, props.id, e).catch(() => {});
    },
    fichiers: (op, q) => api.carte.fichiers(sync.projectId, props.id, op, q),
    ecrireFichier: (corps) => api.carte.ecrireFichier(sync.projectId, props.id, corps),
    echap: () => props.onEchap?.(),
    annuler: (retablir) => props.onAnnuler?.(retablir),
    battement: () => garde.battement(),
    pret: () => {
      pret = true;
      garde.battement();
      pont.envoyerEtat(el()?.etat ?? {});
      pont.envoyerTheme(themeCourant());
    },
  };
  const pont = creerPontHote(hote, () => cadre?.contentWindow ?? null);

  /** (Re)charge la page de la carte depuis le moteur. */
  const charger = async () => {
    pret = false;
    try {
      const r = await demanderAdresse(voisinage.gels(props.id));
      chargements += 1;
      voisinage.charger(membre);
      pont.nouveauChargement();
      garde.charger(chargements === 1);
      // Ensemble : sans quoi une carte figée reparaît d'abord à son ancienne
      // adresse, dans le processus qu'elle bloque.
      batch(() => {
        setReseau(r.reseau);
        setIndisponible(null);
        setFige(false);
        // Vide, elle n'a pas de cadre : son premier code ne se chargera qu'une fois.
        setAdresse(vide() ? null : `${r.adresse}${r.adresse.includes("?") ? "&" : "?"}v=${chargements}`);
      });
    } catch (e) {
      setIndisponible((e as Error).message);
    }
  };
  const recharger = () => {
    setErreurs([]);
    void charger();
  };

  // Le code change : les erreurs passées ne comptent plus, la carte se
  // recharge après 300 ms de calme.
  let attente: ReturnType<typeof setTimeout> | undefined;
  createEffect(
    on(
      () => cleDeChargement(sync, props.id),
      (_, avant) => {
        if (avant === undefined) return void charger();
        setErreurs([]);
        clearTimeout(attente);
        attente = setTimeout(() => void charger(), 300);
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
  const surMessage = (e: MessageEvent) => pont.recevoir(e);
  const surTheme = new MutationObserver(() => pret && pont.envoyerTheme(themeCourant()));
  const verification = setInterval(() => garde.verifier(), 1000);
  onMount(() => {
    window.addEventListener("message", surMessage);
    surTheme.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "style", "data-accent"] });
  });
  onCleanup(() => {
    window.removeEventListener("message", surMessage);
    finBus();
    finFichiers();
    surTheme.disconnect();
    clearInterval(verification);
    clearTimeout(attente);
    garde.arreter();
    voisinage.sortir(membre);
  });

  /** Pas encore de code : la carte dit quoi faire au lieu d'un cadre blanc. */
  const vide = () => !["html", "css", "js"].some((c) => (el()?.[c as "html"] ?? "").trim());
  const marqueReseau = () => libelleReseau(reseau());
  const couleurs = () => el()?.couleursPropres ?? [];
  const accorder = () => sync.edit((d) => S.accorderReseau(d, props.id, reseau().origines), "réseau accordé");

  return (
    <div class="carte-corps">
      <div class="carte-marques">
        <Show when={marqueReseau()}>
          <span class="carte-marque" title={reseau().origines.join(", ")}>
            {marqueReseau()}
          </span>
        </Show>
        <Show when={reseau().sorte === "demande" || reseau().sorte === "refuse"}>
          <button class="small" onPointerDown={(e) => e.stopPropagation()} onClick={accorder}>
            Autoriser le réseau
          </button>
        </Show>
        <Show when={couleurs().length > 0}>
          <span class="carte-marque attention" title={`Couleurs écrites en dur : ${couleurs().join(", ")}`}>
            Couleurs propres
          </span>
        </Show>
        <Show when={marqueModele(el()?.modele, props.modeles)}>
          <span class="carte-marque" title="Ouvre Réglages pour la mettre à jour ou en faire un modèle.">
            {marqueModele(el()?.modele, props.modeles)}
          </span>
        </Show>
        <Show when={erreurs().length > 0}>
          <button
            class="small carte-marque danger"
            onPointerDown={(e) => e.stopPropagation()}
            onClick={() => setVoirErreurs(!voirErreurs())}
          >
            {erreurs().length} erreur{erreurs().length > 1 ? "s" : ""}
          </button>
        </Show>
        <span class="carte-actions">
          <button class="small" onPointerDown={(e) => e.stopPropagation()} onClick={props.onReglages}>
            Réglages
          </button>
          <button class="small" onPointerDown={(e) => e.stopPropagation()} onClick={props.onCode}>
            Code
          </button>
          <button class="small" onPointerDown={(e) => e.stopPropagation()} onClick={recharger}>
            Recharger
          </button>
          <Show when={props.onAgrandir}>
            <button
              class="small"
              aria-pressed={props.agrandie ? "true" : "false"}
              onPointerDown={(e) => e.stopPropagation()}
              onClick={() => props.onAgrandir?.()}
            >
              {props.agrandie ? "Réduire" : "Agrandir"}
            </button>
            <button class="small" onPointerDown={(e) => e.stopPropagation()} onClick={() => props.onPleinEcran?.()}>
              Plein écran
            </button>
          </Show>
        </span>
      </div>
      <Show when={voirErreurs() && erreurs().length > 0}>
        <ul class="carte-erreurs" role="list">
          <For each={erreurs()}>
            {(e) => (
              <li class="mono small">
                {e.champ}
                {e.ligne ? ` ligne ${e.ligne}` : ""} : {e.message}
              </li>
            )}
          </For>
        </ul>
      </Show>
      <Show
        when={!fige() && !indisponible() && !vide()}
        fallback={
          <Show
            when={vide()}
            fallback={
              <div class="carte-figee">
                <p>{indisponible() ?? "Carte figée : elle ne répondait plus."}</p>
                <button onClick={recharger}>Recharger</button>
              </div>
            }
          >
            <div class="carte-figee">
              <p>Cette carte est vide. Écris son code, ou choisis-la et demande à un agent de la construire.</p>
              <button onPointerDown={(e) => e.stopPropagation()} onClick={props.onCode}>
                Écrire le code
              </button>
            </div>
          </Show>
        }
      >
        <Show when={adresse()}>
          <iframe
            ref={cadre}
            class="carte-cadre"
            title={el()?.text || "Carte"}
            sandbox="allow-scripts allow-forms"
            referrerpolicy="no-referrer"
            src={adresse()!}
          />
        </Show>
      </Show>
    </div>
  );
}
