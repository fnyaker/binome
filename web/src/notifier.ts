// Le bouton « Notifier l'agent » et les marques « observé par X » du canevas
// (voir docs/notifier.md). Le moteur calcule les changements, en Rust ; ici,
// seulement ce que l'interface affiche et envoie.

import type { ObservationJSON } from "./schema";
import { tr, trn } from "./langues/langue";

/** Un agent tel que le bouton le montre. */
export interface AgentNomme {
  id: string;
  name: string;
}

/** Cible du bouton : `""` l'agent par défaut, l'id d'un autre agent, ou `"tous"`. */
export const TOUS = "tous";

/** Les choix du menu : l'agent par défaut (le premier), les autres, puis tous. */
export function optionsNotifier(agents: AgentNomme[]): { valeur: string; libelle: string }[] {
  if (agents.length === 0) return [];
  const [defaut, ...autres] = agents;
  const options = [
    { valeur: "", libelle: tr("{name} (par défaut)", { name: defaut.name }) },
    ...autres.map((a) => ({ valeur: a.id, libelle: a.name })),
  ];
  return agents.length > 1 ? [...options, { valeur: TOUS, libelle: tr("@tous") }] : options;
}

/** La cible si elle existe encore, sinon l'agent par défaut. */
export function cibleValide(cible: string, agents: AgentNomme[]): string {
  if (cible === TOUS) return TOUS;
  return agents.slice(1).some((a) => a.id === cible) ? cible : "";
}

/** Les changements qui attendent la cible : pour tous, l'agent le plus en retard. */
export function enAttente(counts: Record<string, number>, cible: string, agents: AgentNomme[]): number {
  if (cible === TOUS) return Math.max(0, ...agents.map((a) => counts[a.id] ?? 0));
  const id = cible === "" ? agents[0]?.id : cible;
  return (id !== undefined ? counts[id] : undefined) ?? 0;
}

/** Le message du bouton pour le moteur. */
export function messageNotifier(cible: string): { type: "notify"; agentId?: string; all?: boolean } {
  if (cible === TOUS) return { type: "notify", all: true };
  return cible === "" ? { type: "notify" } : { type: "notify", agentId: cible };
}

/** Le libellé accessible du bouton, avec le compteur. */
export const libelleNotifier = (n: number): string =>
  n === 0
    ? tr("Notifier l'agent : aucun changement en attente")
    : trn(n, "Notifier l'agent : {n} changement en attente", "Notifier l'agent : {n} changements en attente");

/** Les observations d'un élément, ou d'un canevas, avec leur id. */
export function observationsDe(
  toutes: Record<string, ObservationJSON> | undefined,
  cible: { element?: string; canvas?: string },
): [string, ObservationJSON][] {
  return Object.entries(toutes ?? {}).filter(([, o]) =>
    cible.element !== undefined ? o.element === cible.element : cible.canvas !== undefined && o.canvas === cible.canvas,
  );
}

/** « observé par X » : le nom actuel de l'agent, sinon celui gardé avec
 * l'observation. Hors du fil principal, son id est suivi de celui du fil. */
export function libelleObservation(o: ObservationJSON, agents: AgentNomme[]): string {
  const nom = agents.find((a) => a.id === o.agent.split("@")[0])?.name ?? (o.agentName || o.agent);
  return o.action === "notifier" ? tr("observé par {nom}", { nom }) : tr("observé par {nom} (dans un nouveau fil)", { nom });
}
