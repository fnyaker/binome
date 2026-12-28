import { Show, createEffect, createSignal, on, onCleanup } from "solid-js";

import { api } from "./api";

import type { Essai } from "./essai";
import ArretUrgence from "./components/ArretUrgence";
import VueEssai from "./components/Essai";
import Palette from "./components/Palette";
import ProjectList from "./components/ProjectList";
import ProjectView from "./components/ProjectView";
import { suivreInternet } from "./internet";
import { suivreMoi } from "./moi";
import { RYTHME, cible, relireCentre, relireVues } from "./nouvelles";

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

export default function App(props: { essai: Essai | null }) {
  if (props.essai) return <VueEssai essai={props.essai} />;
  suivreNouvelles();
  suivreInternet(api.connexion);
  suivreMoi();
  return (
    <>
      <ArretUrgence projectId={route()} />
      <Show when={route()} keyed fallback={<ProjectList onOpen={openProject} />}>
        {(id) => <ProjectView projectId={id} onLeave={() => openProject(null)} />}
      </Show>
      <Palette projet={route()} onProjet={openProject} />
    </>
  );
}
