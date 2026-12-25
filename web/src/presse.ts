// Copier et coller des éléments du canevas, d'un canevas, d'un projet ou d'un
// onglet à l'autre. Le presse-papiers du système ne porte que leur texte et
// une clé ; les éléments restent dans ce navigateur : une page étrangère ne
// peut pas y glisser une carte.

import type { Copie } from "./schema";

const RANGE = "binome.presse";
const TYPE = "application/x-binome";

/** Les éléments copiés en dernier. */
let presse: { cle: string; copies: Copie[] } | null = null;

/** Lit ce qu'un autre onglet a pu copier depuis. */
function lire() {
  try {
    presse = JSON.parse(localStorage.getItem(RANGE)!) ?? presse;
  } catch {
    // Illisible : ce que cet onglet a copié.
  }
  return presse;
}

type Transfert = Pick<DataTransfer, "setData" | "getData">;

/** Copie dans le presse-papiers. */
export function mettre(t: Transfert, copies: Copie[]) {
  presse = { cle: crypto.randomUUID(), copies };
  t.setData(TYPE, presse.cle);
  t.setData("text/plain", copies.map((c) => c.element.text).join("\n\n"));
  try {
    localStorage.setItem(RANGE, JSON.stringify(presse));
  } catch {
    // Trop gros pour les autres onglets : il se colle au moins dans celui-ci.
    localStorage.removeItem(RANGE);
  }
}

/** Ce que porte le presse-papiers : des éléments, ou du texte pour une note. */
export function prendre(t: Transfert): { copies: Copie[] } | { texte: string } | null {
  const cle = t.getData(TYPE);
  if (cle && lire()?.cle === cle) return { copies: presse!.copies };
  const texte = t.getData("text/plain").trim();
  return texte ? { texte } : null;
}

/** Les derniers éléments copiés, sans passer par le presse-papiers (menu « Coller »). */
export const derniers = (): Copie[] => lire()?.copies ?? [];
