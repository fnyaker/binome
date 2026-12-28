import { LoroDoc, LoroMap } from "loro-crdt";
import { describe, expect, it } from "vitest";

import * as C from "./cadres";
import * as S from "./schema";

const el = (p: Partial<S.ElementJSON> = {}): S.ElementJSON => ({ canvas: "root", kind: "note", x: 0, y: 0, w: 100, h: 100, text: "", ...p });
const cadre = (p: Partial<S.ElementJSON> = {}) => el({ kind: "cadre", w: 400, h: 400, ...p });

function projet(elements: C.Elements = {}) {
  const doc = new LoroDoc();
  const root = doc.getMap("canvases").setContainer("root", new LoroMap());
  root.set("name", "Canevas principal");
  root.set("parent", null);
  for (const [id, e] of Object.entries(elements)) {
    const m = doc.getMap("elements").setContainer(id, new LoroMap());
    for (const [k, v] of Object.entries(e)) m.set(k, v as never);
  }
  doc.commit();
  return doc;
}
const lus = (doc: LoroDoc) => (doc.toJSON() as S.ProjectJSON).elements;

describe("l'appartenance à un cadre", () => {
  const l = {
    c: cadre(),
    a: el({ cadre: "c" }),
    perdu: el({ cadre: "parti" }),
    note: el({ cadre: "a" }),
    ailleurs: el({ cadre: "c", canvas: "autre" }),
    dedans: cadre({ cadre: "c" }),
    seul: el(),
  };

  it("ne compte que si le cadre existe, sur le même canevas, et n'est pas dans un cadre", () => {
    expect(Object.keys(l).map((id) => C.cadreDe(l, id))).toEqual([null, "c", null, null, null, null, null]);
    expect(C.cadreDe(l, "absent")).toBeNull();
    expect(C.membres(l, "c")).toEqual(["a"]);
    expect(C.membres(l, "a")).toEqual([]);
    expect(C.membres(l, "parti")).toEqual([]);
  });

  it("un cadre emporte son contenu, une fois chacun", () => {
    expect(C.avecContenu(l, ["a", "c", "seul"])).toEqual(["a", "c", "seul"]);
    expect(C.avecContenu(l, ["c"])).toEqual(["c", "a"]);
  });

  it("plié, il cache ce qu'il contient et n'a plus que son titre", () => {
    expect(C.cachee(l, "a")).toBe(false);
    const p = { ...l, c: cadre({ plie: true, x: 5, y: 6 }) };
    expect(["c", "a", "seul"].map((id) => C.cachee(p, id))).toEqual([false, true, false]);
    expect(["c", "a", "seul"].map((id) => C.montrable(p, id))).toEqual(["c", "c", "seul"]);
    expect(C.boiteDe(p.c)).toEqual({ x: 5, y: 6, w: 400, h: 44 });
    expect(C.boiteDe(l.c)).toEqual({ x: 0, y: 0, w: 400, h: 400 });
    expect(C.boiteDe(el({ plie: true })).h).toBe(100);
  });
});

describe("le cadre où tombe un élément", () => {
  const la = (x: number, y: number, autres: C.Elements, p: Partial<S.ElementJSON> = {}) =>
    C.sous({ ...autres, e: el({ x: x - 50, y: y - 50, ...p }) }, "e");

  it("contient son centre, bord de gauche et du haut compris", () => {
    const c = { c: cadre({ x: 100, y: 200 }) };
    expect([la(100, 200, c), la(499, 599, c)]).toEqual(["c", "c"]);
    expect([la(99, 300, c), la(500, 300, c), la(300, 199, c), la(300, 600, c)]).toEqual([null, null, null, null]);
  });

  it("n'est ni plié, ni d'un autre canevas, et un cadre n'entre nulle part", () => {
    expect(la(50, 50, { c: cadre({ plie: true }) })).toBeNull();
    expect(la(50, 50, { c: cadre({ canvas: "autre" }) })).toBeNull();
    expect(la(50, 50, { c: el({ w: 400, h: 400 }) })).toBeNull();
    expect(la(50, 50, { c: cadre() }, { kind: "cadre" })).toBeNull();
  });

  it("est le sien tant qu'il y est, même plié, sinon celui de devant", () => {
    const deux = { a: cadre({ z: 2 }), b: cadre({ z: 1 }), c: cadre({ z: 1 }) };
    expect(la(50, 50, deux)).toBe("a");
    expect(la(50, 50, { b: deux.b, a: deux.a })).toBe("a");
    expect(la(50, 50, deux, { cadre: "b" })).toBe("b");
    expect(la(500, 50, deux, { cadre: "b" })).toBeNull();
    expect(la(50, 50, { c: deux.c, b: deux.b })).toBe("c");
    expect(la(50, 50, { b: deux.b, c: deux.c })).toBe("c");
    expect(la(50, 50, { a: cadre(), b: cadre({ z: -1 }) })).toBe("a");
    expect(la(50, 50, { a: cadre({ z: -1 }), b: cadre({ z: -2 }) })).toBe("a");
    expect(la(50, 50, { a: cadre({ plie: true }) }, { cadre: "a" })).toBe("a");
  });
});

it("un cadre tiré à la souris prend ce qu'il touche, et un cadre s'il le couvre", () => {
  const l = { c: cadre({ x: 100, y: 100 }), n: el({ x: 100, y: 100 }), p: cadre({ x: 100, y: 100, plie: true }) };
  const vu = (x: number, y: number, w: number, h: number) => ["n", "p", "c"].filter((id) => C.pris(l, id, { x, y, w, h }));
  expect(vu(100, 100, 400, 400)).toEqual(["n", "p", "c"]);
  expect(vu(150, 120, 10, 10)).toEqual(["n", "p"]);
  expect(vu(150, 150, 10, 10)).toEqual(["n"]);
  for (const [x, y, w, h] of [[101, 100, 500, 500], [100, 101, 500, 500], [0, 0, 499, 900], [0, 0, 900, 499]]) expect(vu(x, y, w, h)).toEqual(["n", "p"]);
});

describe("les gestes d'un cadre dans le document", () => {
  it("ce qu'on déplace y entre et en sort, sauf avec son cadre", () => {
    const doc = projet({ c: cadre(), a: el(), b: el({ x: 900, cadre: "c" }), d: el({ x: 900, cadre: "d2" }), d2: cadre({ x: 2000 }) });
    C.rejoindre(doc, ["a", "b", "absent", "c"]);
    expect(lus(doc)).toMatchObject({ a: { cadre: "c" }, b: { cadre: "c" } });
    C.rejoindre(doc, ["b", "d", "d2"]);
    expect("cadre" in lus(doc).b).toBe(false);
    expect(lus(doc).d.cadre).toBe("d2");
    expect("cadre" in lus(doc).c).toBe(false);
  });

  it("une place inchangée n'écrit rien", () => {
    const doc = projet({ c: cadre(), a: el({ cadre: "c" }), b: el({ x: 900 }) });
    const avant = doc.frontiers();
    C.rejoindre(doc, ["a", "b"]);
    doc.commit();
    expect(doc.frontiers()).toEqual(avant);
  });

  it("grouper entoure le choix, sans les cadres ni les autres canevas", () => {
    const doc = projet({ a: el(), b: el({ x: 200, y: 50 }), c: cadre({ x: 5000 }), l: el({ canvas: "autre" }) });
    const id = C.grouper(doc, "root", ["a", "b", "c", "l", "absent"])!;
    const p = lus(doc);
    expect(p[id]).toEqual({ canvas: "root", kind: "cadre", text: "", x: -24, y: -68, w: 348, h: 242 });
    expect(C.membres(p, id).sort()).toEqual(["a", "b"]);
    expect("cadre" in p.c || "cadre" in p.l).toBe(false);
    expect(C.grouper(doc, "root", ["c", "absent"])).toBeNull();
    // Regroupé, un élément change de cadre.
    const deux = C.grouper(doc, "root", ["a"])!;
    expect(lus(doc).a.cadre).toBe(deux);
  });

  it("ajuster le serre autour de son contenu ; vide, il ne change pas", () => {
    const doc = projet({ c: cadre({ w: 900 }), a: el({ x: 200, y: 200, cadre: "c" }), v: cadre({ x: 3000 }) });
    C.ajuster(doc, "c");
    C.ajuster(doc, "v");
    expect(lus(doc)).toMatchObject({ c: { x: 176, y: 132, w: 148, h: 192 }, v: { x: 3000, w: 400 } });
  });

  it("plier se retient, déplier n'en laisse rien", () => {
    const doc = projet({ c: cadre() });
    C.plier(doc, "c", true);
    expect(lus(doc).c.plie).toBe(true);
    C.plier(doc, "c", false);
    expect("plie" in lus(doc).c).toBe(false);
  });

  it("deux humains sur le même cadre ne perdent jamais un élément", () => {
    const doc = projet({ c: cadre(), d: cadre({ x: 1000 }), a: el() });
    const autre = LoroDoc.fromSnapshot(doc.export({ mode: "snapshot" }));
    // L'un met la carte dans un cadre, l'autre dans un second.
    C.rejoindre(doc, ["a"]);
    S.moveElement(autre, "a", 1010, 0);
    C.rejoindre(autre, ["a"]);
    doc.commit();
    autre.commit();
    doc.import(autre.export({ mode: "update" }));
    autre.import(doc.export({ mode: "update" }));
    expect(lus(doc)).toEqual(lus(autre));
    expect(["c", "d"]).toContain(C.cadreDe(lus(doc), "a"));
    // L'un efface le cadre pendant que l'autre y dépose.
    const la = C.cadreDe(lus(doc), "a")!;
    S.removeElement(doc, la);
    S.createNote(autre, "root", lus(autre)[la].x + 20, 20, "déposée");
    doc.import(autre.export({ mode: "update" }));
    const fin = lus(doc);
    expect(fin[la]).toBeUndefined();
    expect(Object.keys(fin)).toHaveLength(3);
    expect(Object.keys(fin).map((id) => C.cadreDe(fin, id))).toEqual([null, null, null]);
  });
});

describe("l'ordre de lecture", () => {
  it("va par rangées posées à la main, puis cadre par cadre", () => {
    const l = {
      bas: el({ y: 600 }),
      d: el({ x: 300, y: 0 }),
      g: el({ x: 0, y: 49 }),
      sousG: el({ x: 0, y: 150 }),
      c: cadre({ x: 1000, y: 10 }),
      dedans2: el({ x: 1200, y: 60, cadre: "c" }),
      dedans1: el({ x: 1020, y: 80, cadre: "c" }),
    };
    expect(C.lecture(l, Object.keys(l))).toEqual(["g", "d", "c", "dedans1", "dedans2", "sousG", "bas"]);
    // Sans son cadre, un élément garde sa place.
    expect(C.lecture(l, ["dedans1", "d"])).toEqual(["d", "dedans1"]);
    expect(C.lecture(l, [])).toEqual([]);
  });

  it("au bord : la moitié d'une hauteur commence la rangée suivante", () => {
    expect(C.lecture({ a: el({ x: 10 }), b: el({ y: 50 }) }, ["b", "a"])).toEqual(["a", "b"]);
    expect(C.lecture({ a: el({ x: 10 }), b: el({ y: 49 }) }, ["a", "b"])).toEqual(["b", "a"]);
    // Une rangée se compte depuis son premier, pas de proche en proche.
    const l = { a: el({ x: 20 }), b: el({ x: 10, y: 40 }), c: el({ y: 80 }) };
    expect(C.lecture(l, ["c", "b", "a"])).toEqual(["b", "a", "c"]);
    // Au même endroit, toujours le même ordre.
    expect(C.lecture({ b: el(), a: el() }, ["b", "a"])).toEqual(["a", "b"]);
    // Un cadre plié n'est haut que de son titre.
    expect(C.lecture({ c: cadre({ x: 10, plie: true }), a: el({ y: 30 }) }, ["c", "a"])).toEqual(["c", "a"]);
  });
});
