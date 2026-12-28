// Glisser-déposer un fichier, coller une image. Dans le canevas
// (docs/cartes.md § 14), le moteur copie le fichier dans le dossier de travail ;
// l'original n'est jamais déplacé. Dans la conversation, l'image se joint au
// message (docs/captures.md).

import { tr } from "./langues/langue";

type Transfert = { files?: FileList | null; types?: readonly string[]; items?: DataTransferItemList | null } | null;

/** Le transfert porte-t-il des fichiers (et non un texte ou un lien) ? */
// pas-un-texte : le type que donne le navigateur
export const porteDesFichiers = (t: Transfert) => !!t?.types?.includes("Files");

/** Les noms des dossiers d'un glisser-déposer : le navigateur les donne comme
 * des fichiers, que personne ne peut lire. */
export const dossiersDe = (t: Transfert): string[] =>
  // Stryker disable next-line ArrayDeclaration: ce qui n'est pas un élément déposé n'a pas de webkitGetAsEntry
  [...(t?.items ?? [])].flatMap((i) => {
    const e = i.webkitGetAsEntry?.();
    return e?.isDirectory ? [e.name] : [];
  });

/** Quoi faire d'un dossier déposé ; `null` s'il n'y en a pas. */
export const avisDossiers = (noms: string[]): string | null =>
  noms.length === 0
    ? null
    : tr("{noms} : un dossier ne se copie pas. Partage-le avec les agents dans Réglages du projet, « Dossiers ».", { noms: noms.join(", ") });

/** Les fichiers d'un glisser-déposer ou d'un collage, sans les dossiers. */
export function fichiersDe(t: Transfert): File[] {
  const dossiers = dossiersDe(t);
  return [...(t?.files ?? [])].filter((f) => !dossiers.includes(f.name));
}

/** Un fichier lâché à côté ne remplace pas Binome par ce fichier. */
export function garderLaPage(w: Pick<Window, "addEventListener">) {
  for (const sorte of ["dragover", "drop"] as const) {
    w.addEventListener(sorte, (e) => {
      if (e.defaultPrevented || !porteDesFichiers(e.dataTransfer)) return;
      e.preventDefault();
      e.dataTransfer!.dropEffect = "none";
    });
  }
}

/** Les images d'un collage : on ne colle pas un fichier quelconque dans le fil. */
export const imagesDe = (t: Transfert): File[] => fichiersDe(t).filter((f) => f.type.startsWith("image/"));

/** La taille de la carte qui montrera ce fichier, à peu près : Tableau, ou Fichier. */
export const tailleDepot = (nom: string) => (/\.[ct]sv$/i.test(nom) ? { w: 560, h: 360 } : { w: 640, h: 520 });

/** Le nom d'une image collée : le sien, sinon « collage » et l'extension de son type. */
export function nomCollage(f: File): string {
  if (f.name) return f.name;
  return `collage.${f.type.split("/")[1] || "png"}`;
}
