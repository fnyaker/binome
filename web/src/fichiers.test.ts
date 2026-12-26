import { describe, expect, it } from "vitest";

import {
  avisDossiers,
  dossiersDe,
  fichiersDe,
  garderLaPage,
  imagesDe,
  nomCollage,
  porteDesFichiers,
  tailleDepot,
} from "./fichiers";

const transfert = (files: File[], types: string[] = ["Files"]) => ({ files: files as unknown as FileList, types });

describe("glisser-déposer et coller", () => {
  it("reconnaît un transfert qui porte des fichiers", () => {
    expect(porteDesFichiers(transfert([]))).toBe(true);
    expect(porteDesFichiers(transfert([], ["text/plain"]))).toBe(false);
    expect(porteDesFichiers(null)).toBe(false);
    // Un transfert sans types (un vieux navigateur, un test) n'en porte pas.
    expect(porteDesFichiers({ files: null })).toBe(false);
  });

  it("prend les fichiers, et les images seules pour un collage", () => {
    const png = new File(["x"], "a.png", { type: "image/png" });
    const txt = new File(["y"], "b.txt", { type: "text/plain" });
    expect(fichiersDe(transfert([png, txt]))).toEqual([png, txt]);
    expect(fichiersDe(null)).toEqual([]);
    expect(imagesDe(transfert([png, txt]))).toEqual([png]);
    expect(imagesDe(null)).toEqual([]);
  });

  it("sait la taille de la carte qui montrera un fichier", () => {
    expect(tailleDepot("mesures.CSV")).toEqual({ w: 560, h: 360 });
    expect(tailleDepot("a.tsv")).toEqual({ w: 560, h: 360 });
    for (const nom of ["a.csv.txt", "csv", "a.xsv", "rapport.pdf"]) expect(tailleDepot(nom)).toEqual({ w: 640, h: 520 });
  });

  it("met les dossiers à part et dit quoi en faire", () => {
    const entree = (name: string, isDirectory: boolean) => ({ webkitGetAsEntry: () => ({ name, isDirectory }) });
    const t = {
      ...transfert([new File(["x"], "a.txt"), new File([], "photos")]),
      items: [entree("a.txt", false), entree("photos", true), { webkitGetAsEntry: () => null }, {}] as unknown as DataTransferItemList,
    };
    expect(dossiersDe(t)).toEqual(["photos"]);
    expect(fichiersDe(t).map((f) => f.name)).toEqual(["a.txt"]);
    expect(dossiersDe(null)).toEqual([]);
    expect(avisDossiers([])).toBeNull();
    expect(avisDossiers(["photos", "sons"])).toMatch(/^photos, sons : un dossier ne se copie pas\. .*« Dossiers »/);
  });

  it("garde la page quand un fichier tombe à côté", () => {
    const w = new EventTarget();
    garderLaPage(w as Window);
    const lacher = (sorte: string, types: string[], pris = false) => {
      const e = Object.assign(new Event(sorte, { cancelable: true }), { dataTransfer: { types, dropEffect: "copy" } });
      if (pris) e.preventDefault();
      w.dispatchEvent(e);
      return [e.defaultPrevented, e.dataTransfer.dropEffect];
    };
    expect(lacher("dragover", ["Files"])).toEqual([true, "none"]);
    expect(lacher("drop", ["Files"])).toEqual([true, "none"]);
    expect(lacher("drop", ["text/plain"])).toEqual([false, "copy"]);
    expect(lacher("drop", ["Files"], true)).toEqual([true, "copy"]);
  });

  it("nomme une image collée d'après son type si elle n'a pas de nom", () => {
    expect(nomCollage(new File(["x"], "capture.png", { type: "image/png" }))).toBe("capture.png");
    expect(nomCollage(new File(["x"], "", { type: "image/jpeg" }))).toBe("collage.jpeg");
    expect(nomCollage(new File(["x"], "", { type: "" }))).toBe("collage.png");
  });
});
