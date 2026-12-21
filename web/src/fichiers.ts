// Glisser-déposer un fichier dans le canevas, coller une image dans le fil
// ou le canevas (docs/cartes.md § 14) : le moteur copie le fichier dans le
// dossier de travail ; l'original n'est jamais déplacé.

type Transfert = { files?: FileList | null; types?: readonly string[] } | null;

/** Le transfert porte-t-il des fichiers (et non un texte ou un lien) ? */
export const porteDesFichiers = (t: Transfert) => !!t?.types?.includes("Files");

/** Les fichiers d'un glisser-déposer ou d'un collage. */
export const fichiersDe = (t: Transfert): File[] => [...(t?.files ?? [])];

/** Les images d'un collage : on ne colle pas un fichier quelconque dans le fil. */
export const imagesDe = (t: Transfert): File[] => fichiersDe(t).filter((f) => f.type.startsWith("image/"));

/** Écart entre les cartes de plusieurs fichiers déposés d'un coup. */
const CASCADE = 32;

/** Les places des cartes de `n` fichiers déposés en (x, y), en cascade. */
export const placesDepot = (x: number, y: number, n: number) =>
  Array.from({ length: n }, (_, i) => ({ x: x + i * CASCADE, y: y + i * CASCADE }));

/** Le nom d'une image collée : le sien, sinon « collage » et l'extension de son type. */
export function nomCollage(f: File): string {
  if (f.name) return f.name;
  return `collage.${f.type.split("/")[1] || "png"}`;
}

/** Ce que le message dit d'une image collée : sa copie dans le dossier de travail. */
export const mentionCollage = (chemin: string) => `[image collée : ${chemin}]`;
