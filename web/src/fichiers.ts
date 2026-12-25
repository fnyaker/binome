// Glisser-déposer un fichier, coller une image. Dans le canevas
// (docs/cartes.md § 14), le moteur copie le fichier dans le dossier de travail ;
// l'original n'est jamais déplacé. Dans la conversation, l'image se joint au
// message (docs/captures.md).

type Transfert = { files?: FileList | null; types?: readonly string[] } | null;

/** Le transfert porte-t-il des fichiers (et non un texte ou un lien) ? */
export const porteDesFichiers = (t: Transfert) => !!t?.types?.includes("Files");

/** Les fichiers d'un glisser-déposer ou d'un collage. */
export const fichiersDe = (t: Transfert): File[] => [...(t?.files ?? [])];

/** Les images d'un collage : on ne colle pas un fichier quelconque dans le fil. */
export const imagesDe = (t: Transfert): File[] => fichiersDe(t).filter((f) => f.type.startsWith("image/"));

/** La taille de la carte qui montrera ce fichier (`cartes/fichiers.rs`). */
export const tailleDepot = (nom: string) => (/\.[ct]sv$/i.test(nom) ? { w: 560, h: 360 } : { w: 360, h: 240 });

/** Le nom d'une image collée : le sien, sinon « collage » et l'extension de son type. */
export function nomCollage(f: File): string {
  if (f.name) return f.name;
  return `collage.${f.type.split("/")[1] || "png"}`;
}
