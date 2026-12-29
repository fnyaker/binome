// Les droits d'une carte vus de l'interface (docs/cartes.md § 6). L'état du
// réseau d'une carte vient du moteur (`GET …/adresse`) ; seul le mode d'un
// canevas, pour sa barre, se calcule ici.

import { tr } from "../langues/langue";

/** Le réseau des cartes d'un canevas : carte par carte, toutes, aucune. */
export type ModeReseau = "ask" | "all" | "none";

export const MODES_RESEAU_CARTES: { valeur: ModeReseau; libelle: string }[] = [
  { valeur: "ask", libelle: tr("carte par carte") },
  { valeur: "all", libelle: tr("toutes les cartes") },
  { valeur: "none", libelle: tr("aucune") },
];

const estMode = (v: unknown): v is ModeReseau => MODES_RESEAU_CARTES.some((m) => m.valeur === v);

/** Le mode d'un canevas, sinon de son parent, et ainsi de suite ; sinon `defaut`. */
export function modeCanevas(
  canvases: Record<string, { parent: string | null; cardNetwork?: unknown }>,
  id: string,
  defaut: ModeReseau,
): ModeReseau {
  const vus = new Set<string>();
  for (let c: string | null = id; c && canvases[c] && !vus.has(c); c = canvases[c].parent) {
    vus.add(c);
    const mode = canvases[c].cardNetwork;
    if (estMode(mode)) return mode;
  }
  return defaut;
}

/** L'état du réseau d'une carte, tel que le moteur le donne. */
export interface ReseauCarte {
  sorte: string;
  origines: string[];
}

const LIBELLES: Record<string, string> = {
  demande: tr("Réseau demandé"),
  accorde: tr("Réseau accordé"),
  refuse: tr("Réseau refusé"),
  libre: tr("Réseau libre"),
  ferme: tr("Réseau fermé"),
};

/** La marque de l'en-tête d'une carte ; rien si elle ne demande pas le réseau. */
export function libelleReseau(r: ReseauCarte): string | null {
  return LIBELLES[r.sorte] ?? null;
}

export interface Manifeste {
  lit: string[];
  modifie: string[];
  reseau: string[];
  bibliotheques: string[];
  /** Les noms des tunnels. */
  tunnels: string[];
}

/** Le manifeste rangé dans un élément ; une liste mal formée compte comme vide. */
export function manifesteDe(el: { manifeste?: unknown }): Manifeste {
  const m = (typeof el.manifeste === "object" && el.manifeste !== null ? el.manifeste : {}) as Record<string, unknown>;
  const liste = (cle: string) =>
    Array.isArray(m[cle]) ? (m[cle] as unknown[]).filter((v): v is string => typeof v === "string") : [];
  const tunnels = Object.keys(Object(m.tunnels));
  return { tunnels, lit: liste("lit"), modifie: liste("modifie"), reseau: liste("reseau"), bibliotheques: liste("bibliotheques") };
}
