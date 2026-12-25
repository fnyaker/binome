import { LoroDoc } from "loro-crdt";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { Annulation } from "./annulation";

let doc: LoroDoc;
let a: Annulation;
const cles = () => Object.keys(doc.getMap("e").toJSON()).sort().join("");
const ecrire = (cle: string) => {
  doc.getMap("e").set(cle, 1);
  doc.commit();
  a.ecrit();
};
/** Le moteur écrit pour l'humain : le changement arrive d'ailleurs. */
const poser = (cle: string, entretemps = () => {}) => {
  const moteur = new LoroDoc();
  moteur.import(doc.export({ mode: "snapshot" }));
  moteur.getMap("e").set(cle, 1);
  moteur.commit();
  doc.import(moteur.export({ mode: "update" }));
  entretemps();
  a.noter(() => doc.getMap("e").delete(cle));
};

beforeEach(() => {
  doc = new LoroDoc();
  a = new Annulation(doc);
});

describe("Annulation", () => {
  it("n'a rien à faire au départ", () => {
    expect([a.canUndo(), a.canRedo(), a.undo(), a.redo()]).toEqual([false, false, false, false]);
  });

  it("annule ce qu'a posé le moteur à sa place parmi les gestes, et le rétablit", () => {
    ecrire("a");
    poser("b");
    // Rapproché du premier geste, il reste une étape à part.
    ecrire("c");
    poser("d");
    const etapes = [];
    while (a.canUndo()) {
      expect(a.undo()).toBe(true);
      etapes.push(cles());
    }
    expect(etapes).toEqual(["abc", "ab", "a", ""]);
    const retour = [];
    while (a.canRedo()) {
      expect(a.redo()).toBe(true);
      retour.push(cles());
    }
    expect(retour).toEqual(["a", "ab", "abc", "abcd"]);
    // Et encore : ce qui a été rétabli s'annule de même.
    a.undo();
    expect(cles()).toBe("abc");
    a.undo();
    expect(cles()).toBe("ab");
  });

  it("n'offre plus de rétablir après un nouveau geste", () => {
    poser("a");
    a.undo();
    ecrire("b");
    expect(a.canRedo()).toBe(false);
    a.undo();
    poser("c");
    expect(a.canRedo()).toBe(false);
    poser("d");
    a.undo();
    poser("e");
    expect(a.canRedo()).toBe(false);
  });

  it("fond en une étape les écritures rapprochées, sauf la première après une pose", () => {
    vi.useFakeTimers();
    ecrire("a");
    ecrire("b");
    a.undo();
    expect(cles()).toBe("");
    poser("c");
    ecrire("d");
    ecrire("e");
    a.undo();
    expect(cles()).toBe("c");
    vi.useRealTimers();
  });

  it("sépare d'une pose les gestes d'avant et d'après, même rapprochés", () => {
    // Un geste fait pendant que la réponse du moteur était en route.
    poser("a", () => ecrire("b"));
    ecrire("c");
    a.undo();
    expect(cles()).toBe("ab");
  });

  it("s'annule même quand la pose est tout ce qu'il y a", () => {
    poser("a");
    expect(a.canUndo()).toBe(true);
    a.undo();
    expect([cles(), a.canUndo(), a.canRedo()]).toEqual(["", false, true]);
  });

  it("sépare un geste du précédent, même rapproché", () => {
    ecrire("a");
    a.separer();
    ecrire("b");
    a.undo();
    expect(cles()).toBe("a");
  });

  it("annule d'un coup tout un glissement, même lent", async () => {
    a.grouper();
    a.grouper();
    ecrire("a");
    await new Promise((ok) => setTimeout(ok, 850));
    ecrire("b");
    a.degrouper();
    a.undo();
    expect(cles()).toBe("");
  });
});
