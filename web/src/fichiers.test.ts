import { describe, expect, it } from "vitest";

import { fichiersDe, imagesDe, mentionCollage, nomCollage, placesDepot, porteDesFichiers } from "./fichiers";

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

  it("pose les cartes de plusieurs fichiers en cascade", () => {
    expect(placesDepot(10, 20, 3)).toEqual([
      { x: 10, y: 20 },
      { x: 42, y: 52 },
      { x: 74, y: 84 },
    ]);
    expect(placesDepot(0, 0, 0)).toEqual([]);
  });

  it("nomme une image collée d'après son type si elle n'a pas de nom", () => {
    expect(nomCollage(new File(["x"], "capture.png", { type: "image/png" }))).toBe("capture.png");
    expect(nomCollage(new File(["x"], "", { type: "image/jpeg" }))).toBe("collage.jpeg");
    expect(nomCollage(new File(["x"], "", { type: "" }))).toBe("collage.png");
  });

  it("cite la copie dans le message", () => {
    expect(mentionCollage("deposes/capture.png")).toBe("[image collée : deposes/capture.png]");
  });
});
