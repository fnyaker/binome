import { LoroDoc } from "loro-crdt";
import { describe, expect, it } from "vitest";

import type { ProjectJSON } from "./schema";
import * as S from "./signets";

const lus = (doc: LoroDoc) => (doc.toJSON() as ProjectJSON).signets!;

describe("les signets", () => {
  it("se gardent, se renomment et s'effacent", () => {
    const doc = new LoroDoc();
    const a = S.garder(doc, " Vue ", "root", { x: 1.4, y: -2.6, w: 800.2, h: 600 });
    const b = S.garder(doc, "B", "sous", { x: 0, y: 0, w: 1, h: 1 });
    expect(lus(doc)[a]).toEqual({ nom: "Vue", canevas: "root", x: 1, y: -3, w: 800, h: 600, ordre: 1 });
    expect(lus(doc)[b].ordre).toBe(2);
    S.renommer(doc, a, " Autre ");
    S.renommer(doc, "absent", "X");
    expect(lus(doc)[a].nom).toBe("Autre");
    S.effacer(doc, a);
    expect(Object.keys(lus(doc))).toEqual([b]);
    // Celui d'après passe après le dernier, pas au rang libéré.
    const c = S.garder(doc, "C", "root", { x: 0, y: 0, w: 1, h: 1 });
    expect(lus(doc)[c].ordre).toBe(3);
  });

  it("se listent dans leur ordre, sans ceux d'un canevas disparu ni d'une vue vide", () => {
    const s = (canevas: string, ordre: number, w = 10, h = 10) => ({ nom: "", canevas, x: 0, y: 0, w, h, ordre });
    const p = {
      canvases: { root: { name: "", parent: null } },
      signets: { c: s("root", 2), b: s("root", 1), a: s("root", 1), d: s("parti", 0), e: s("root", 0, 0), f: s("root", 0, 10, 0) },
    };
    expect(S.lister(p).map(([id]) => id)).toEqual(["a", "b", "c"]);
    expect(S.lister({ canvases: {} })).toEqual([]);
  });

  it("rend la même vue, ou tout ce qu'elle montrait dans une vue d'une autre forme", () => {
    expect(S.retrouver({ x: 100, y: 50, w: 400, h: 300 }, 800, 600)).toEqual({ z: 2, x: -200, y: -100 });
    expect(S.retrouver({ x: 0, y: 0, w: 400, h: 300 }, 800, 300)).toEqual({ z: 1, x: 200, y: 0 });
    expect(S.retrouver({ x: 0, y: 0, w: 800, h: 100 }, 400, 600)).toEqual({ z: 0.5, x: 0, y: 275 });
    expect(S.retrouver({ x: 0, y: 0, w: 1, h: 1 }, 800, 600).z).toBe(3);
    expect(S.retrouver({ x: 0, y: 0, w: 1e6, h: 1 }, 800, 600).z).toBe(0.1);
  });
});
