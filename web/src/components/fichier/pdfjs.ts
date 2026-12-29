// pdf.js, chargé à la première demande. Tout ce dont il a besoin est servi par
// Binome. Les scripts et les formulaires dynamiques (XFA) d'un PDF ne sont
// jamais lancés : le fichier n'est pas de confiance.

import ouvrier from "pdfjs-dist/build/pdf.worker.min.mjs?url";

import { sessionToken } from "../../api";
import { tr } from "../../langues/langue";

export type Pdfjs = typeof import("pdfjs-dist");
export type VuesPdf = typeof import("pdfjs-dist/web/pdf_viewer.mjs");

let charge: Promise<{ pdfjs: Pdfjs; vues: VuesPdf }> | undefined;

export function chargerPdfjs() {
  charge ??= (async () => {
    const pdfjs = await import("pdfjs-dist");
    pdfjs.GlobalWorkerOptions.workerSrc = ouvrier;
    // Sa visionneuse le cherche là.
    (globalThis as unknown as { pdfjsLib: Pdfjs }).pdfjsLib = pdfjs;
    return { pdfjs, vues: await import("pdfjs-dist/web/pdf_viewer.mjs") };
  })().catch(() => {
    charge = undefined;
    throw new Error(tr("Le lecteur de PDF ne s'est pas chargé. Recharge la page."));
  });
  return charge;
}

/** Ouvre un PDF servi par le moteur ; il se lit par morceaux. */
export const ouvrirPdf = (pdfjs: Pdfjs, adresse: string) =>
  pdfjs.getDocument({
    url: new URL(adresse, location.href).href,
    httpHeaders: { "x-binome-token": sessionToken() },
    cMapUrl: "/pdfjs/cmaps/",
    cMapPacked: true,
    standardFontDataUrl: "/pdfjs/standard_fonts/",
    wasmUrl: "/pdfjs/wasm/",
    iccUrl: "/pdfjs/iccs/",
    enableXfa: false,
  });
