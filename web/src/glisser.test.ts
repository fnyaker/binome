import { LoroDoc } from "loro-crdt";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { Annulation } from "./annulation";
import { grouper } from "./cadres";
import { glisser, tenir } from "./glisser";
import * as S from "./schema";

let images: (() => void)[];
beforeEach(() => {
  images = [];
  vi.stubGlobal("requestAnimationFrame", (f: () => void) => images.push(f));
  vi.stubGlobal("cancelAnimationFrame", (n: number) => (images[n - 1] = () => {}));
});
afterEach(() => vi.unstubAllGlobals());
const image = () => images.splice(0).forEach((f) => f());

/** Un projet qui s'écrit et s'annule comme le vrai. */
function projet() {
  const doc = new LoroDoc();
  const state = S.emptyProject();
  const lire = () => {
    const neuf = (doc.toJSON() as S.ProjectJSON).elements ?? {};
    for (const id of Object.keys(state.elements)) delete state.elements[id];
    Object.assign(state.elements, neuf);
  };
  const undo = new Annulation(doc);
  const messages: (string | undefined)[] = [];
  const edit = (f: (d: LoroDoc) => void, message?: string) => {
    undo.geste(() => (f(doc), doc.commit()));
    messages.push(message);
    lire();
  };
  return { doc, state, undo, edit, messages, lire, el: (id: string) => state.elements[id] };
}

describe("tenir un élément", () => {
  const deux = () => {
    const p = projet();
    let [a, b, c] = ["", "", ""];
    p.edit((d) => {
      a = S.createNote(d, "root", 0, 0);
      b = S.createNote(d, "root", 2000, 0);
      c = grouper(d, "root", [a])!;
    });
    p.messages.length = 0;
    return { p, a, b, c };
  };

  it("écrit une fois par image, à l'échelle de la vue, et s'annule d'un coup", () => {
    const { p, b } = deux();
    const t = tenir(p, [b], "move", () => 2);
    t.bouger(10, 0);
    t.bouger(100, 40);
    expect(p.el(b).x).toBe(2000);
    image();
    expect(p.el(b)).toMatchObject({ x: 2050, y: 20 });
    t.bouger(200, 40);
    t.finir();
    expect(p.el(b).x).toBe(2100);
    image();
    expect(p.messages).toEqual(["déplacement", "déplacement"]);
    p.undo.undo();
    p.lire();
    expect(p.el(b)).toMatchObject({ x: 2000, y: 0 });
  });

  it("un cadre emporte son contenu ; l'agrandir ne change pas les cartes", () => {
    const { p, a, c } = deux();
    const cadres = vi.fn();
    const t = tenir(p, [c], "move", () => 1, cadres);
    t.bouger(100, 100);
    t.finir();
    expect([p.el(c).x, p.el(a).x, p.el(a).cadre]).toEqual([76, 100, c]);
    expect(cadres.mock.calls).toEqual([[[]], [[]]]);
    const r = tenir(p, [c], "resize", () => 1, cadres);
    r.bouger(-150, 0);
    r.finir();
    expect([p.el(c).w, p.el(a).x, p.el(a).cadre]).toEqual([120, 100, c]);
    expect(p.messages.at(-1)).toBe("redimensionnement");
  });

  it("montre le cadre où il tombe, y entre au lâcher, et en sort de même", () => {
    const { p, b, c } = deux();
    const cadres = vi.fn();
    let t = tenir(p, [b], "move", () => 1, cadres);
    t.bouger(-2000, 0);
    image();
    expect(cadres).toHaveBeenLastCalledWith([c]);
    // Lâché seulement : tant qu'on le tient, il n'y est pas.
    expect(p.el(b).cadre).toBeUndefined();
    t.finir();
    expect(cadres).toHaveBeenLastCalledWith([]);
    expect(p.el(b).cadre).toBe(c);
    expect(new Set(p.messages)).toEqual(new Set(["déplacement"]));
    t = tenir(p, [b], "move", () => 1);
    t.bouger(3000, 0);
    t.finir();
    expect(p.el(b).cadre).toBeUndefined();
    // Sorti et déplacé : une seule étape.
    p.undo.undo();
    p.lire();
    expect(p.el(b)).toMatchObject({ x: 0, cadre: c });
  });

  it("supprimé entre-temps, ou jamais bougé : rien ne s'écrit", () => {
    const { p, a, b } = deux();
    tenir(p, [b], "move", () => 1).finir();
    expect(p.messages).toEqual([]);
    const t = tenir(p, [a, b], "move", () => 1);
    t.bouger(5, 5);
    p.edit((d) => S.deleteElement(d, b));
    t.finir();
    expect(p.el(b)).toBeUndefined();
    expect(p.el(a).x).toBe(5);
  });
});

describe("glisser à la souris", () => {
  const geste = (o: Partial<PointerEvent> = {}, dans?: string) => {
    const tete = document.createElement("div");
    tete.innerHTML = "<input /><span></span>";
    tete.setPointerCapture = vi.fn();
    const prise = { bouger: vi.fn(), finir: vi.fn() };
    const g = { choisir: vi.fn(), seul: vi.fn(), tenir: vi.fn(() => prise) };
    const e = { button: 0, pointerType: "mouse", shiftKey: false, clientX: 10, clientY: 10, pointerId: 1, target: dans ? tete.querySelector(dans) : tete, currentTarget: tete, preventDefault: vi.fn(), stopPropagation: vi.fn(), ...o };
    glisser(e as never, g);
    const aller = (nom: string, x = 0, y = 0) => tete.dispatchEvent(new MouseEvent(nom, { clientX: 10 + x, clientY: 10 + y }));
    return { g, prise, aller, e };
  };

  it("un clic tremblant choisit, sans déplacer", () => {
    const { g, prise, aller } = geste();
    expect(g.choisir).toHaveBeenCalledWith(false);
    aller("pointermove", 2, 2);
    expect(prise.bouger).not.toHaveBeenCalled();
    aller("pointerup");
    expect(g.seul).toHaveBeenCalledOnce();
  });

  it("au-delà, il déplace jusqu'à ce qu'on lâche", () => {
    const { g, prise, aller } = geste({}, "span");
    aller("pointermove", 3, 0);
    aller("pointermove", 1, 0);
    expect(prise.bouger.mock.calls).toEqual([[3, 0], [1, 0]]);
    aller("pointercancel");
    expect(prise.finir).toHaveBeenCalledOnce();
    expect(g.seul).not.toHaveBeenCalled();
    aller("pointermove", 9, 9);
    aller("pointerup");
    expect(prise.bouger).toHaveBeenCalledTimes(2);
    expect(prise.finir).toHaveBeenCalledOnce();
  });

  it("avec Maj, il ajoute au choix ; un champ, le doigt, un autre bouton gardent leur geste", () => {
    const maj = geste({ shiftKey: true });
    expect(maj.g.choisir).toHaveBeenCalledWith(true);
    expect(maj.g.tenir).not.toHaveBeenCalled();
    for (const { g, e } of [geste({}, "input"), geste({ pointerType: "touch" }), geste({ button: 2 })]) {
      expect(g.choisir).not.toHaveBeenCalled();
      expect(e.preventDefault).not.toHaveBeenCalled();
    }
  });
});
