// L'image d'une zone : ce que l'agent verra d'une annotation.

import { type Zone, coupe } from "../../annotations";
import { tr } from "../../langues/langue";

/** Le plus long côté, en pixels : de quoi lire, sans alourdir le message. */
export const COTE_MAX = 1600;

export function enPng(toile: HTMLCanvasElement): Promise<Blob> {
  return new Promise((ok, non) => {
    const refus = () => non(new Error(tr("Cette image ne se laisse pas découper.")));
    try {
      toile.toBlob((b) => (b ? ok(b) : refus()), "image/png");
    } catch {
      refus();
    }
  });
}

/** Découpe `source`, de `w` sur `h` pixels. */
export function decouper(source: CanvasImageSource, w: number, h: number, zone?: Zone): Promise<Blob> {
  const c = coupe(zone, w, h, COTE_MAX);
  const toile = document.createElement("canvas");
  [toile.width, toile.height] = [c.L, c.H];
  toile.getContext("2d")!.drawImage(source, c.x, c.y, c.w, c.h, 0, 0, c.L, c.H);
  return enPng(toile);
}
