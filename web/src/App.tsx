import { Show, createSignal } from "solid-js";

import ArretUrgence from "./components/ArretUrgence";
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

export default function App() {
  return (
    <>
      <ArretUrgence projectId={route()} />
      <Show when={route()} keyed fallback={<ProjectList onOpen={openProject} />}>
        {(id) => <ProjectView projectId={id} onLeave={() => openProject(null)} />}
      </Show>
    </>
  );
}
