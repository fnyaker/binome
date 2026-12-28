// Les droits des agents : outils de Binome retirés par familles, commandes
// interdites ou toujours demandées, accords retenus. Miroir de
// `binome_store::permissions` (voir docs/securite.md § 2).

import type { Accord, FamilleOutils } from "./api";
import type { Permission } from "./chat";
import { permissionLabel } from "./securite";

/** Chaque famille, comme l'humain la lit. */
export const FAMILLES: { valeur: FamilleOutils; libelle: string }[] = [
  { valeur: "canevas", libelle: "Canevas" },
  { valeur: "cartes", libelle: "Cartes" },
  { valeur: "fichiers", libelle: "Fichiers montrés et réservés" },
  { valeur: "recettes", libelle: "Recettes et aperçu" },
  { valeur: "flux", libelle: "Flux" },
  { valeur: "git", libelle: "Git" },
  { valeur: "connaissances", libelle: "Recherche et mémoire" },
];

/** Les familles retirées, celle-ci retirée ou rendue ; toujours dans le même
 * ordre. */
export function basculerFamille(retirees: string[], famille: string): FamilleOutils[] {
  const change = (f: string) => (f === famille ? !retirees.includes(f) : retirees.includes(f));
  return FAMILLES.map((f) => f.valeur).filter(change);
}

export const AIDE_FAMILLES =
  "Décochée, une famille n'est plus proposée à l'agent et lui est refusée. Écrire dans le fil et rendre une tâche restent toujours ; le navigateur se règle dans « Réseau ».";

/** Ce que ces règles ne garantissent pas, dit là où on les écrit. */
export const AIDE_COMMANDES =
  "Un motif par ligne, * pour n'importe quoi : docker *, npm publish. Binome ne voit que les commandes que le harness lui demande : une commande lancée sans demander, ou écrite autrement, passe. Pour une vraie barrière, mets l'agent dans un conteneur.";

/** Celle de l'autre liste : les mêmes motifs, les mêmes limites. */
export const AIDE_DEMANDEES = "Mêmes motifs. Demandées même quand les demandes du harness sont automatiques ou déjà accordées.";

/** Ce qu'un accord retenu permet : « Autorisation du harness », ou le domaine. */
export const quoiAccord = (a: Accord): string => (a.domain ? `Réseau : ${a.domain}` : permissionLabel(a.kind));

/** L'avis du canevas pour la demande la plus ancienne. */
export function ditDemande(demandes: Permission[], agents: { id: string; name: string }[]): string {
  const p = demandes[0]!;
  const nom = agents.find((a) => a.id === p.agentId)?.name ?? "Un agent";
  const autres = demandes.length - 1;
  const reste = autres === 0 ? "" : autres === 1 ? " (et une autre demande)" : ` (et ${autres} autres demandes)`;
  return `${nom} attend ton accord${reste} : ${p.title}`;
}
