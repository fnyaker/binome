import { createResource, onCleanup } from "solid-js";

import { type ModeleInfo, api } from "../api";
import { surPlugins } from "../plugins";
import type { ProjectSync } from "../sync";

/** Les modèles de cartes, relus quand ceux du projet changent (un agent en garde un). */
export function creerListeModeles(sync: ProjectSync) {
  const [modeles, { refetch }] = createResource(
    () => JSON.stringify(Object.entries(sync.state.modeles ?? {}).map(([id, m]) => [id, m.version])),
    () => api.modeles.lister(sync.projectId).catch(() => [] as ModeleInfo[]),
  );
  // Un plugin allumé ajoute les siens ; éteint, il les reprend.
  onCleanup(surPlugins(() => void refetch()));
  return [modeles, refetch] as const;
}
