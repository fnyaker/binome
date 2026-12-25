import { describe, expect, it } from "vitest";

import { fichiersDe, imagesDe, nomCollage, porteDesFichiers } from "./fichiers";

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

  it("nomme une image collée d'après son type si elle n'a pas de nom", () => {
    expect(nomCollage(new File(["x"], "capture.png", { type: "image/png" }))).toBe("capture.png");
    expect(nomCollage(new File(["x"], "", { type: "image/jpeg" }))).toBe("collage.jpeg");
    expect(nomCollage(new File(["x"], "", { type: "" }))).toBe("collage.png");
  });
});
