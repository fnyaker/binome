// Ranger le canevas (docs/reperes.md § 2) : le moteur calcule, d'un seul geste.

import { entetes } from "./api";
import type { Versions } from "./sync";
import { tr } from "./langues/langue";

/** Ce qu'on range : un cadre, des éléments ou un canevas. */
export type ARanger = { cadre: string } | { elements: string[] } | { canevas: string };

/** Rend ce qui a bougé, et de quoi l'annuler (`ProjectSync.pose`). */
export async function ranger(projet: string, quoi: ARanger): Promise<{ elements: string[] } & Versions> {
  const res = await fetch(`/api/projects/${encodeURIComponent(projet)}/ranger`, {
    method: "POST",
    headers: { "content-type": "application/json", ...entetes() },
    body: JSON.stringify(quoi),
  });
  const texte = await res.text();
  if (!res.ok) throw new Error(texte || tr("Erreur {status}", { status: res.status }));
  return JSON.parse(texte);
}
