// Par où l'on arrive dans Binome (docs/telephone.md) : une notification touchée
// (`?projet=…&voir=message:…`) ou un raccourci de l'icône (`?raccourci=dicter`).

import { type Ou, lireVisite } from "./nouvelles";

const LIEUX: readonly Ou["t"][] = ["message", "agent", "flux", "carte", "apercu", "code", "reglage"];

export type Raccourci = "dicter" | "notifications";

export interface Arrivee {
  projet: string | null;
  /** Ce qu'il faut montrer dans ce projet. */
  ou: Ou | null;
  raccourci: Raccourci | null;
  /** Un partage reçu n'a pas pu être gardé (public/sw.js). */
  partageRate: boolean;
}

export function lireArrivee(recherche: string): Arrivee {
  const p = new URLSearchParams(recherche);
  const projet = p.get("projet");
  const voir = p.get("voir");
  const lieu = LIEUX.find((l) => voir?.startsWith(`${l}:`));
  const id = lieu && voir!.slice(lieu.length + 1);
  const r = p.get("raccourci");
  return {
    projet,
    ou: projet && lieu && id ? { t: lieu, id } : null,
    raccourci: r === "dicter" || r === "notifications" ? r : null,
    partageRate: p.get("partage") === "rate",
  };
}

const VISITE = "binome.visite:";

/** Le dernier projet où l'humain a fait un geste sur cet appareil. */
export function dernierProjet(): string | null {
  let dernier: { id: string; vu: number } | null = null;
  for (let i = 0; i < localStorage.length; i++) {
    const cle = localStorage.key(i)!;
    // Stryker disable next-line ConditionalExpression : une autre clé donnerait un nom sans visite, donc rien
    if (!cle.startsWith(VISITE)) continue;
    const id = cle.slice(VISITE.length);
    const vu = lireVisite(id)?.vu ?? 0;
    if (vu > (dernier?.vu ?? 0)) dernier = { id, vu };
  }
  return dernier?.id ?? null;
}
