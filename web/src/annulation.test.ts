import { LoroDoc } from "loro-crdt";
import { createEffect, createRoot } from "solid-js";
import { beforeEach, describe, expect, it } from "vitest";

import { Annulation } from "./annulation";

let doc: LoroDoc;
let a: Annulation;
const cles = () => Object.keys(doc.getMap("e").toJSON()).sort().join("");
const ecrire = (cle: string, suite?: string) =>
  a.geste(() => {
    doc.getMap("e").set(cle, 1);
    doc.commit();
  }, suite);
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

  it("fond en une étape les écritures rapprochées d'une même suite, et elles seules", () => {
    ecrire("a", "note 1");
    ecrire("b", "note 1");
    ecrire("c", "note 2");
    ecrire("d");
    ecrire("e");
    const etapes = [];
    while (a.canUndo()) {
      a.undo();
      etapes.push(cles());
    }
    expect(etapes).toEqual(["abcd", "abc", "ab", ""]);
  });

  it("coupe une suite trop lente, une pose ou une annulation", async () => {
    ecrire("a", "s");
    await new Promise((ok) => setTimeout(ok, 850));
    ecrire("b", "s");
    a.undo();
    expect(cles()).toBe("a");
    ecrire("c", "s");
    a.undo();
    expect(cles()).toBe("a");
    poser("d");
    ecrire("e", "s");
    ecrire("f", "s");
    a.undo();
    expect(cles()).toBe("ad");
  });

  it("se dit au journal, sans déteindre sur le geste suivant", () => {
    const dit = () => doc.getChangeAt(doc.frontiers()[0]).message;
    a.undo();
    a.redo();
    ecrire("a");
    expect(dit()).toBeUndefined();
    a.undo();
    expect(dit()).toBe("annulation");
    a.redo();
    expect(dit()).toBe("rétablissement");
    poser("b");
    a.undo();
    expect(dit()).toBe("annulation");
    a.redo();
    expect(dit()).toBe("rétablissement");
    ecrire("c");
    expect(dit()).toBeUndefined();
  });

  it("dit à l'interface qu'il y a de quoi annuler ou rétablir", () => {
    const vu: string[] = [];
    createRoot((finir) => {
      createEffect(() => vu.push(`${a.canUndo()} ${a.canRedo()}`));
      return finir;
    });
    ecrire("a");
    a.undo();
    poser("b");
    expect([...new Set(vu)]).toEqual(["false false", "true false", "false true"]);
    expect(vu.at(-1)).toBe("true false");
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

  it("fait suivre au dernier geste ce qui change dehors, sans étape de plus", () => {
    const pile = (v: number | null) =>
      a.geste(() => {
        doc.getMap("e").set("pile", v);
        doc.commit();
      });
    const vu: string[] = [];
    const dit = () => `${doc.getMap("e").get("pile")} ${vu.splice(0)}`;
    pile(1);
    pile(2);
    pile(null);
    a.joindre((annuler) => vu.push(annuler ? "rendu" : "refait"));
    pile(3);
    const pas = (agir: () => boolean) => (expect(agir()).toBe(true), dit());
    // Deux allers-retours : le dehors ne suit que son geste, à chaque fois.
    for (let i = 0; i < 2; i++) {
      expect([pas(a.undo), pas(a.undo), pas(a.undo), pas(a.undo)]).toEqual(["null ", "2 rendu", "1 ", "undefined "]);
      expect(a.canUndo()).toBe(false);
      expect([pas(a.redo), pas(a.redo), pas(a.redo), pas(a.redo)]).toEqual(["1 ", "2 ", "null refait", "3 "]);
      expect(a.canRedo()).toBe(false);
    }
  });
});
