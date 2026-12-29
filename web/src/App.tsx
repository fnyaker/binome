import { Show, createEffect, createSignal, on, onCleanup } from "solid-js";

import { api } from "./api";

import { type Arrivee, dernierProjet, lireArrivee } from "./arrivee";
import type { Essai } from "./essai";
import ArretUrgence from "./components/ArretUrgence";
import VueEssai from "./components/Essai";
import Modal from "./components/Modal";
import FenetrePartage from "./components/PartageRecu";
import Palette from "./components/Palette";
import ProjectList from "./components/ProjectList";
import ProjectView from "./components/ProjectView";
import { suivreInternet } from "./internet";
import { setAppelee } from "./micro";
import { suivreMoi } from "./moi";
import { RYTHME, cible, relireCentre, relireVues, setCible } from "./nouvelles";
import { type PartageRecu, lirePartage } from "./partageRecu";
import { entretenirSonnerie, suivreRegard } from "./sonnerie";
import { tr } from "./langues/langue";

/** Navigation minimale : `?projet=<id>` ouvre un projet. */
const [route, setRoute] = createSignal(new URLSearchParams(location.search).get("projet"));
window.addEventListener("popstate", () =>
  setRoute(new URLSearchParams(location.search).get("projet")),
);

export function openProject(id: string | null) {
  history.pushState(null, "", id ? `/?projet=${id}` : "/");
  setRoute(id);
}

/** Le centre de notifications se relit tant que la page est là. */
function suivreNouvelles() {
  const relire = () => void relireCentre(api.notifications, route);
  // Aussi en changeant de projet : ce qu'on vient de quitter attend peut-être.
  createEffect(on(route, relire));
  const minuterie = setInterval(relire, RYTHME);
  window.addEventListener("focus", relire);
  window.addEventListener("storage", relireVues);
  onCleanup(() => {
    clearInterval(minuterie);
    window.removeEventListener("focus", relire);
    window.removeEventListener("storage", relireVues);
  });
  // Une nouvelle d'un autre projet : on l'ouvre, il ira la montrer.
  createEffect(() => {
    const c = cible();
    if (c && c.projet !== route()) openProject(c.projet);
  });
}

/** Suit ce que demande l'adresse : une notification touchée, un raccourci. */
function arriver({ projet, ou, raccourci }: Arrivee) {
  if (projet && ou) setCible({ projet, ou });
  if (raccourci !== "dicter") return;
  const dernier = dernierProjet();
  if (!dernier) return;
  setAppelee("raccourci");
  openProject(dernier);
}

/** Une notification touchée, Binome déjà ouvert : le service worker la passe à
 * la page au lieu d'en ouvrir une autre (public/sw.js). */
function suivreServiceWorker() {
  const recevoir = (e: MessageEvent) => {
    const aller: unknown = e.data?.aller;
    if (typeof aller !== "string") return;
    const { search } = new URL(aller, location.origin);
    const { projet, ou } = lireArrivee(search);
    if (projet && projet !== route()) openProject(projet);
    if (projet && ou) setCible({ projet, ou });
  };
  const sw = navigator.serviceWorker;
  sw?.addEventListener("message", recevoir);
  onCleanup(() => sw?.removeEventListener("message", recevoir));
}

export default function App(props: { essai: Essai | null }) {
  if (props.essai) return <VueEssai essai={props.essai} />;
  const depart = lireArrivee(location.search);
  // L'adresse a servi : recharger la page ne recommence pas.
  if (location.search) history.replaceState(history.state, "", depart.projet ? `/?projet=${depart.projet}` : "/");
  arriver(depart);
  suivreServiceWorker();
  onCleanup(suivreRegard());
  // Le moteur injoignable : les réglages le diront, et la page réessaiera.
  void entretenirSonnerie().catch(() => undefined);
  const [partage, setPartage] = createSignal<PartageRecu | null>(null);
  const [partageRate, setPartageRate] = createSignal(depart.partageRate);
  void lirePartage().then(setPartage, () => setPartageRate(true));
  suivreNouvelles();
  suivreInternet(api.connexion);
  suivreMoi();
  return (
    <>
      <ArretUrgence projectId={route()} />
      <Show when={route()} keyed fallback={<ProjectList onOpen={openProject} nouvelles={depart.raccourci === "notifications"} />}>
        {(id) => <ProjectView projectId={id} onLeave={() => openProject(null)} />}
      </Show>
      <Palette projet={route()} onProjet={openProject} />
      <Show when={partage()} keyed>
        {(p) => <FenetrePartage partage={p} projet={route()} onOuvrir={openProject} onClose={() => setPartage(null)} />}
      </Show>
      <Show when={partageRate()}>
        <Modal title={tr("Partage perdu")} onClose={() => setPartageRate(false)}>
          <p>{tr("Ce que tu as partagé n'a pas pu être gardé : il n'y a peut-être plus assez de place sur l'appareil. Partage-le de nouveau, un fichier à la fois.")}</p>
        </Modal>
      </Show>
    </>
  );
}
