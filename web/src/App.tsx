import { Show, createSignal } from "solid-js";

import type { Essai } from "./essai";
import ArretUrgence from "./components/ArretUrgence";
import VueEssai from "./components/Essai";
import Palette from "./components/Palette";
import ProjectList from "./components/ProjectList";
import ProjectView from "./components/ProjectView";

/** Navigation minimale : `?projet=<id>` ouvre un projet. */
const [route, setRoute] = createSignal(new URLSearchParams(location.search).get("projet"));
window.addEventListener("popstate", () =>
  setRoute(new URLSearchParams(location.search).get("projet")),
);

export function openProject(id: string | null) {
  history.pushState(null, "", id ? `/?projet=${id}` : "/");
  setRoute(id);
}

export default function App(props: { essai: Essai | null }) {
  if (props.essai) return <VueEssai essai={props.essai} />;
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
