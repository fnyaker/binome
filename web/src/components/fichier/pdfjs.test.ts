import { beforeEach, expect, it, vi } from "vitest";

import { sessionToken } from "../../api";

const visionneuse = vi.hoisted(() => ({ casse: true }));
const pdfjs = vi.hoisted(() => ({ GlobalWorkerOptions: { workerSrc: "" }, getDocument: vi.fn((o: object) => o) }));
vi.mock("pdfjs-dist", () => pdfjs);
vi.mock("pdfjs-dist/build/pdf.worker.min.mjs?url", () => ({ default: "/ouvrier.mjs" }));
vi.mock("pdfjs-dist/web/pdf_viewer.mjs", () => {
  // La vraie le cherche là en se chargeant.
  if (visionneuse.casse || !(globalThis as { pdfjsLib?: unknown }).pdfjsLib) throw new Error("réseau");
  return { PDFViewer: "vue" };
});

beforeEach(() => vi.resetModules());

it("se charge une fois ; un échec se dit et se réessaie", async () => {
  const { chargerPdfjs } = await import("./pdfjs");
  await expect(chargerPdfjs()).rejects.toThrow("Le lecteur de PDF ne s'est pas chargé. Recharge la page.");
  visionneuse.casse = false;
  const charge = chargerPdfjs();
  expect(chargerPdfjs()).toBe(charge);
  expect((await charge).vues.PDFViewer).toBe("vue");
  expect(pdfjs.GlobalWorkerOptions.workerSrc).toBe("/ouvrier.mjs");
});

it("un PDF s'ouvre avec le jeton, sans script ni formulaire dynamique, tout servi par Binome", async () => {
  const { ouvrirPdf } = await import("./pdfjs");
  expect(ouvrirPdf(pdfjs as never, "/api/a.pdf")).toEqual({
    url: `${location.origin}/api/a.pdf`,
    httpHeaders: { "x-binome-token": sessionToken() },
    cMapUrl: "/pdfjs/cmaps/",
    cMapPacked: true,
    standardFontDataUrl: "/pdfjs/standard_fonts/",
    wasmUrl: "/pdfjs/wasm/",
    iccUrl: "/pdfjs/iccs/",
    enableXfa: false,
  });
});
