// Comparer deux images, ou deux pages de PDF, pixel à pixel (docs/fichier.md § 2).

import { region, tr } from "./langues/langue";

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

/** L'image des écarts, et la part de l'image qui a changé (de 0 à 1). Sans un
 * tableau par pixel, la page va aussi vite qu'un module WebAssembly
 * (docs/rust.md § 8). */
export function ecarts(avant: Pixels, apres: Pixels, couleur: Couleur): Pixels & { part: number } {
  const [width, height] = [Math.max(avant.width, apres.width), Math.max(avant.height, apres.height)];
  const data = new Uint8ClampedArray(width * height * 4);
  const [p, q] = [avant.data, apres.data];
  let n = 0;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const dansP = x < avant.width && y < avant.height;
      const dansQ = x < apres.width && y < apres.height;
      const i = (y * avant.width + x) * 4;
      const j = (y * apres.width + x) * 4;
      const k = (y * width + x) * 4;
      // Le transparent se lit sur du papier blanc.
      const tp = p[i + 3] / 255;
      const tq = q[j + 3] / 255;
      const blancP = 255 * (1 - tp);
      const blancQ = 255 * (1 - tq);
      const r = q[j] * tq + blancQ;
      const v = q[j + 1] * tq + blancQ;
      const b = q[j + 2] * tq + blancQ;
      const change =
        dansP && dansQ
          ? Math.abs(p[i] * tp + blancP - r) > SEUIL ||
            Math.abs(p[i + 1] * tp + blancP - v) > SEUIL ||
            Math.abs(p[i + 2] * tp + blancP - b) > SEUIL
          : dansP !== dansQ;
      data[k + 3] = 255;
      if (change) {
        n++;
        data[k] = couleur[0];
        data[k + 1] = couleur[1];
        data[k + 2] = couleur[2];
      } else {
        const gris = dansQ ? 255 - (255 - (r + v + b) / 3) * PALE : 255;
        data[k] = gris;
        data[k + 1] = gris;
        data[k + 2] = gris;
      }
    }
  }
  return { width, height, data, part: width * height ? n / (width * height) : 0 };
}

/** « 2,3 % a changé » ; ce qui a changé à peine se dit aussi. */
export function partDite(part: number): string {
  if (part === 0) return tr("Aucune différence visible");
  if (part < 0.001) return tr("Moins de 0,1 % a changé");
  return tr("{part} % a changé", { part: (part * 100).toLocaleString(region(), { maximumFractionDigits: 1 }) });
}
