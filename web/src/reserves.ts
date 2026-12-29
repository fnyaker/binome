// Les fichiers réservés par les agents (docs/reserves.md).

import { createSignal, onCleanup } from "solid-js";

import { codeApi } from "./codeApi";
import { tr } from "./langues/langue";
import type { ProjectSync } from "./sync";

export interface Reserve {
  /** Un fichier, ou un dossier avec tout ce qu'il contient. */
  chemin: string;
  agent: string;
  nom: string;
  /** Vide : l'agent ne l'a pas dit. */
  pourquoi: string;
  depuis: string;
}

/** La réservation qui tient ce chemin, s'il y en a une. */
export const reserveDe = (reserves: Reserve[], chemin: string): Reserve | undefined =>
  reserves.find((r) => r.chemin === chemin || chemin.startsWith(`${r.chemin}/`));

export const phraseReserve = (r: Reserve): string => 
  r.pourquoi ? tr("Réservé par {nom} : {pourquoi}", { nom: r.nom, pourquoi: r.pourquoi }) : tr("Réservé par {nom}", { nom: r.nom });

/** Les réservations du projet, relues quand elles changent. Une lecture
 * manquée garde les précédentes : ce n'est qu'une indication. */
export function suivreReserves(sync: ProjectSync) {
  const api = codeApi(sync.projectId);
  const [liste, setListe] = createSignal<Reserve[]>([]);
  let demande = {};
  const lire = async () => {
    const n = (demande = {});
    const l = await api.reserves().catch(() => {});
    if (l && n === demande) setListe(l);
  };
  onCleanup(sync.surCode((e) => (e.reserves || !e.fichiers) && void lire()));
  void lire();
  return { liste, liberer: (r: Reserve) => api.liberer(r.agent, r.chemin) };
}
