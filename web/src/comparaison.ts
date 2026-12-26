// Comparer deux images, ou deux pages de PDF, pixel à pixel (docs/fichier.md § 2).

export interface Pixels {
  width: number;
  height: number;
  data: Uint8ClampedArray;
}
export type Couleur = [number, number, number];

/** Un écart plus petit, sur chaque couleur, ne se voit pas : lissage, JPEG. */
export const SEUIL = 24;
/** Ce qui n'a pas changé reste là, en pâle, pour se repérer. */
const PALE = 0.22;

/** Une couleur de `p` sur du papier blanc ; hors de l'image : `null`. */
function lue(p: Pixels, x: number, y: number): Couleur | null {
  if (x >= p.width || y >= p.height) return null;
  const i = (y * p.width + x) * 4;
  const a = p.data[i + 3] / 255;
  const sur = (v: number) => v * a + 255 * (1 - a);
  return [sur(p.data[i]), sur(p.data[i + 1]), sur(p.data[i + 2])];
}

/** L'image des écarts, et la part de l'image qui a changé (de 0 à 1). */
export function ecarts(avant: Pixels, apres: Pixels, couleur: Couleur): Pixels & { part: number } {
  const [width, height] = [Math.max(avant.width, apres.width), Math.max(avant.height, apres.height)];
  const data = new Uint8ClampedArray(width * height * 4);
  let n = 0;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const [a, b] = [lue(avant, x, y), lue(apres, x, y)];
      const change = a && b ? a.some((v, i) => Math.abs(v - b[i]) > SEUIL) : a !== b;
      if (change) n++;
      const gris = b ? 255 - (255 - (b[0] + b[1] + b[2]) / 3) * PALE : 255;
      data.set(change ? [...couleur, 255] : [gris, gris, gris, 255], (y * width + x) * 4);
    }
  }
  return { width, height, data, part: width * height ? n / (width * height) : 0 };
}

/** « 2,3 % a changé » ; ce qui a changé à peine se dit aussi. */
export function partDite(part: number): string {
  if (part === 0) return "Aucune différence visible";
  if (part < 0.001) return "Moins de 0,1 % a changé";
  return `${(part * 100).toLocaleString("fr-FR", { maximumFractionDigits: 1 })} % a changé`;
}
