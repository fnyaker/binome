// Lancer un flux et attendre ce qu'il rend (docs/flux.md § 7).

import { api } from "../api";
import type { ProjectSync } from "../sync";
import { type Recit, direEtat, enCours, enTexte } from "./recits";

/** Le récit complet d'une exécution, une fois finie. */
export async function attendre(sync: Pick<ProjectSync, "projectId" | "finDuFlux">, execution: string): Promise<Recit> {
  const r = await api.flux.recit(sync.projectId, execution);
  if (!enCours(r)) return r;
  await sync.finDuFlux(execution);
  return api.flux.recit(sync.projectId, execution);
}

/** Ce que rend `binome.flux.lancer` à une carte : le résultat, ou l'erreur. */
export async function lancerDeCarte(
  sync: Pick<ProjectSync, "projectId" | "finDuFlux">,
  carte: string,
  nom: string,
  entree: unknown,
): Promise<unknown> {
  const { execution } = await api.flux.deCarte(sync.projectId, carte, nom, entree);
  const r = await attendre(sync, execution);
  if (r.etat === "reussie") return r.sortie ?? null;
  throw new Error(r.erreur ?? [`${direEtat(r)}.`, enTexte(r.sortie)].filter(Boolean).join(" "));
}
