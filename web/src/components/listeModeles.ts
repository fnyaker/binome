import { createResource } from "solid-js";

import { type ModeleInfo, api } from "../api";
import type { ProjectSync } from "../sync";

/** Les modèles de cartes, relus quand ceux du projet changent (un agent en garde un). */
export function creerListeModeles(sync: ProjectSync) {
  const [modeles, { refetch }] = createResource(
    () => JSON.stringify(Object.entries(sync.state.modeles ?? {}).map(([id, m]) => [id, m.version])),
    () => api.modeles.lister(sync.projectId).catch(() => [] as ModeleInfo[]),
  );
  return [modeles, refetch] as const;
}
