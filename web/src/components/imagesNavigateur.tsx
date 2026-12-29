// Ce que le navigateur sait faire des images : les redessiner, regarder un
// partage d'écran. Les règles sont dans captures.ts, testées ; ici, il ne
// reste que l'API du navigateur (couverte par e2e/captures.spec.ts).

import { aChange, imagesCles, nomSortie, pasDuClip, signature, tentatives } from "../captures";
import { tr } from "../langues/langue";

/** Plus grand côté d'une image envoyée. */
const COTE_MAX = 4096;
/** Taille des images comparées pendant un clip. */
const REGARD = { w: 64, h: 36 };

export interface Image {
  nom: string;
  blob: Blob;
}

type Source = HTMLCanvasElement | HTMLVideoElement | ImageBitmap;

const tailleDe = (s: Source) =>
  s instanceof HTMLVideoElement ? { w: s.videoWidth, h: s.videoHeight } : { w: s.width, h: s.height };

export function toile(w: number, h: number): CanvasRenderingContext2D {
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  return c.getContext("2d", { willReadFrequently: true })!;
}

/** Redessine l'image et la réencode sous `maxOctets`. Tout ce qui n'est pas
 * un pixel (position GPS, auteur, autres images d'un GIF) disparaît. */
export async function encoder(source: Source, type: string, nom: string, maxOctets: number): Promise<Image> {
  const { w, h } = tailleDe(source);
  const base = Math.min(1, COTE_MAX / Math.max(w, h));
  for (const t of tentatives(type)) {
    const [l, k] = [w, h].map((v) => Math.max(1, Math.round(v * base * t.echelle)));
    const ctx = toile(l, k);
    ctx.drawImage(source, 0, 0, l, k);
    const blob = await new Promise<Blob | null>((ok) => ctx.canvas.toBlob(ok, t.type, 0.9));
    if (blob && blob.size <= maxOctets) return { nom: nomSortie(nom, t.type), blob };
  }
  throw new Error(tr("{nom} : trop lourde, même réduite (réglage « Taille d'une image »).", { nom: nom || tr("Image") }));
}

/** Une image collée, déposée, choisie ou reçue de `binome capture`. */
export async function lireImage(blob: Blob, nom: string, maxOctets: number): Promise<Image> {
  const bitmap = await createImageBitmap(blob).catch(() => {
    throw new Error(tr("{nom} : illisible par ce navigateur.", { nom: nom || tr("Image") }));
  });
  try {
    return await encoder(bitmap, blob.type, nom, maxOctets);
  } finally {
    bitmap.close();
  }
}

export const partagePossible = () => !!navigator.mediaDevices?.getDisplayMedia;
/** Un écran tactile a sans doute un appareil photo. */
export const photoPossible = () => matchMedia("(pointer: coarse)").matches;

export interface Partage {
  video: HTMLVideoElement;
  arreter: () => void;
}

/** Demande à l'humain quoi partager ; `fini` est appelé une fois, quand le
 * partage s'arrête, d'ici ou du navigateur. */
export async function partager(fini: () => void): Promise<Partage> {
  const flux = await navigator.mediaDevices.getDisplayMedia({ video: true, audio: false });
  let ouvert = true;
  const arreter = () => {
    if (!ouvert) return;
    ouvert = false;
    for (const piste of flux.getTracks()) piste.stop();
    fini();
  };
  for (const piste of flux.getVideoTracks()) piste.addEventListener("ended", arreter);
  const video = document.createElement("video");
  video.muted = true;
  video.srcObject = flux;
  try {
    await video.play();
  } catch (e) {
    arreter();
    throw e;
  }
  return { video, arreter };
}

/** L'image du partage en ce moment. */
export const photographier = (p: Partage, nom: string, maxOctets: number) =>
  encoder(p.video, "image/png", nom, maxOctets);

/** Regarde le partage pendant `secondes` et rend au plus `max` images, celles
 * où l'écran change. S'arrête plus tôt si `continuer` dit non. */
export async function filmer(
  p: Partage,
  secondes: number,
  max: number,
  maxOctets: number,
  continuer: () => boolean,
): Promise<Image[]> {
  const petit = toile(REGARD.w, REGARD.h);
  const vues: { signature: number[]; image: Image }[] = [];
  const pas = pasDuClip(secondes);
  const fin = Date.now() + secondes * 1000;
  for (let i = 0; i < pas && Date.now() < fin && continuer(); i++) {
    petit.drawImage(p.video, 0, 0, REGARD.w, REGARD.h);
    const s = signature(petit.getImageData(0, 0, REGARD.w, REGARD.h).data);
    const derniere = vues[vues.length - 1];
    // Seules les images qui changent sont encodées et gardées en mémoire.
    if (!derniere || aChange(derniere.signature, s)) {
      vues.push({ signature: s, image: await photographier(p, `clip ${vues.length + 1}`, maxOctets) });
    }
    await new Promise((ok) => setTimeout(ok, (secondes * 1000) / pas));
  }
  return imagesCles(vues.map((v) => v.signature), max).map((i) => vues[i].image);
}
