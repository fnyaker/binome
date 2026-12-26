// Les tables de la carte Fichier (docs/fichier.md § 1) : un CSV ou une feuille
// d'un classeur, à trier et à filtrer. Les cellules restent telles qu'écrites.

import { date, nombre } from "./bibliotheques/donnees";

export interface Rang {
  /** Son numéro dans le fichier. */
  n: number;
  cellules: string[];
}
export interface Feuille {
  noms: string[];
  lignes: Rang[];
  /** Les colonnes de nombres, alignées à droite. */
  nombres: boolean[];
}
export interface Tri {
  colonne: number;
  sens: 1 | -1;
}

/** Au-delà, lire la table figerait la page. */
export const TROP_GROS = 20 * 1024 * 1024;

const lettre = (i: number): string => (i < 26 ? "" : lettre(Math.floor(i / 26) - 1)) + String.fromCharCode(65 + (i % 26));

/** Des lignes en table : la première donne les noms si elle n'a que des mots. */
export function deLignes(brutes: string[][]): Feuille {
  const largeur = brutes.reduce((m, l) => Math.max(m, l.length), 0);
  const entete = brutes.length > 1 && brutes[0].every((c) => nombre(c) === null && date(c) === null);
  const noms = Array.from({ length: largeur }, (_, i) => (entete && brutes[0][i]?.trim()) || lettre(i));
  const debut = entete ? 1 : 0;
  const lignes = brutes.slice(debut).map((l, i) => ({
    n: i + debut + 1,
    cellules: Array.from({ length: largeur }, (_, c) => l[c] ?? ""),
  }));
  const nombres = noms.map((_, c) => {
    const pleines = lignes.filter((l) => l.cellules[c].trim() !== "");
    return pleines.length > 0 && pleines.every((l) => nombre(l.cellules[c]) !== null);
  });
  return { noms, lignes, nombres };
}

/** Un en-tête touché : croissant, décroissant, puis l'ordre du fichier. */
export function basculerTri(tri: Tri | null, colonne: number): Tri | null {
  if (tri?.colonne !== colonne) return { colonne, sens: 1 };
  return tri.sens === 1 ? { colonne, sens: -1 } : null;
}

const ORDRE = new Intl.Collator("fr", { numeric: true, sensitivity: "base" });

export function ordonner(lignes: Rang[], tri: Tri | null): Rang[] {
  if (!tri) return lignes;
  const cles = lignes.map((ligne) => {
    const mot = ligne.cellules[tri.colonne].trim();
    return { ligne, mot, valeur: nombre(mot) ?? date(mot) };
  });
  cles.sort((a, b) => {
    // Les vides en bas, quel que soit le sens.
    if (!a.mot || !b.mot) return Number(!a.mot) - Number(!b.mot);
    if (a.valeur !== null && b.valeur !== null) return (a.valeur - b.valeur) * tri.sens;
    const mele = Number(a.valeur === null) - Number(b.valeur === null);
    return (mele || ORDRE.compare(a.mot, b.mot)) * tri.sens;
  });
  return cles.map((c) => c.ligne);
}

const nu = (t: string) => t.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** Les lignes qui contiennent tous les mots cherchés. */
export function filtrer(lignes: Rang[], recherche: string): Rang[] {
  const mots = nu(recherche).split(/\s+/).filter(Boolean);
  if (mots.length === 0) return lignes;
  return lignes.filter((l) => {
    const texte = nu(l.cellules.join("\n"));
    return mots.every((m) => texte.includes(m));
  });
}
