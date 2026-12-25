import { beforeEach, describe, expect, it, vi } from "vitest";

import { type Boite, type Navigation, type OptionsVue, type Vue, cadrer, montrer, naviguer, versPlan, zoomer } from "./vue";

describe("les calculs de la vue", () => {
  it("cadre toute la boîte au milieu, avec sa marge", () => {
    expect(cadrer([0, 0, 100, 50], 232, 232)).toEqual({ k: 2, x: 16, y: 66 });
    expect(cadrer([10, 20, 60, 120], 420, 220, 10)).toEqual({ k: 2, x: 140, y: -30 });
    // Un tout petit dessin ne grossit pas sans fin.
    expect(cadrer([0, 0, 1, 1], 100, 100, 0, 3)).toEqual({ k: 3, x: 48.5, y: 48.5 });
    // Une ligne, un point, une carte plus petite que ses marges.
    expect(cadrer([0, 5, 100, 5], 232, 100)).toEqual({ k: 2, x: 16, y: 40 });
    expect(cadrer([5, 0, 5, 34], 100, 100)).toEqual({ k: 2, x: 40, y: 16 });
    expect(cadrer([3, 4, 3, 4], 100, 100)).toEqual({ k: 1, x: 47, y: 46 });
    expect(cadrer([0, 0, 10, 10], 5, 5).k).toBe(0.1);
  });

  it("zoome en gardant le point sous le doigt, dans ses bornes", () => {
    const v = { k: 2, x: 10, y: 20 };
    const n = zoomer(v, 3, 50, 60, 1);
    expect(n).toEqual({ k: 6, x: -70, y: -60 });
    expect(versPlan(n, 50, 60)).toEqual(versPlan(v, 50, 60));
    expect(zoomer(v, 1e9, 0, 0, 2).k).toBe(4000);
    expect(zoomer(v, 1e-9, 0, 0, 2).k).toBe(0.25);
  });

  it("n'amène une boîte à l'écran que si elle n'y est pas", () => {
    const v = { k: 2, x: 0, y: 0 };
    expect(montrer(v, [0, 0, 50, 25], 100, 50)).toBe(v);
    for (const b of [[-1, 0, 50, 25], [0, -1, 50, 25], [0, 0, 51, 25], [0, 0, 50, 26]] as Boite[]) expect(montrer(v, b, 100, 50)).not.toBe(v);
    expect(montrer(v, [100, 200, 110, 220], 100, 50)).toEqual({ k: 2, x: -160, y: -395 });
  });
});

describe("naviguer", () => {
  let el: HTMLElement;
  let nav: Navigation;
  let vues: Vue[];
  let taille: [number, number];
  let retailler: () => void;
  let boite: Boite | null;
  let o: OptionsVue;
  const capture = vi.fn();
  let focus: boolean;

  beforeEach(() => {
    document.body.replaceChildren();
    el = document.createElement("div");
    document.body.append(el);
    taille = [232, 132];
    Object.defineProperty(el, "clientWidth", { get: () => taille[0] });
    Object.defineProperty(el, "clientHeight", { get: () => taille[1] });
    el.getBoundingClientRect = () => ({ left: 100, top: 200 }) as DOMRect;
    el.setPointerCapture = capture;
    focus = true;
    vi.spyOn(document, "hasFocus").mockImplementation(() => focus);
    vi.stubGlobal("ResizeObserver", class {
      constructor(f: () => void) {
        retailler = f;
      }
      observe(cible: unknown) {
        expect(cible).toBe(el);
      }
    });
    vues = [];
    boite = [0, 0, 100, 50];
    o = { boite: () => boite, dessiner: (v) => void vues.push(v), cliquer: vi.fn(), survoler: vi.fn() };
    nav = naviguer(el, o);
  });
  const doigt = (type: string, x: number, y: number, id = 1, button = 0) => {
    const e = new MouseEvent(type, { clientX: x + 100, clientY: y + 200, button, bubbles: true, cancelable: true });
    Object.defineProperty(e, "pointerId", { value: id });
    el.dispatchEvent(e);
    return e;
  };
  const molette = (deltaY: number, plus: WheelEventInit = {}) => {
    const e = new WheelEvent("wheel", { deltaY, clientX: 116, clientY: 216, cancelable: true, ...plus });
    el.dispatchEvent(e);
    return e.defaultPrevented;
  };
  const touche = (key: string, plus: KeyboardEventInit = {}, cible: Element = el) => {
    const e = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...plus });
    cible.dispatchEvent(e);
    return e.defaultPrevented;
  };

  it("suit la taille avant même le premier cadrage", () => {
    expect(nav.vue()).toEqual({ k: 1, x: 0, y: 0 });
    retailler();
    expect(nav.vue()).toEqual({ k: 2, x: 16, y: 16 });
  });

  it("la molette peut être retenue : son écouteur n'est pas passif", () => {
    const ajouter = vi.spyOn(el, "addEventListener");
    naviguer(el, o);
    expect(ajouter).toHaveBeenCalledWith("wheel", expect.any(Function), { passive: false });
  });

  it("cadre, et suit la taille de la carte tant que personne n'a bougé", () => {
    nav.cadrer();
    expect(nav.vue()).toEqual({ k: 2, x: 16, y: 16 });
    expect(vues).toEqual([nav.vue()]);
    taille = [132, 82];
    retailler();
    expect(nav.vue().k).toBe(1);
    nav.zoomer(2);
    expect(nav.vue()).toEqual({ k: 2, x: -34, y: -9 });
    taille = [232, 132];
    retailler();
    expect(nav.vue().k).toBe(2);
    expect(vues.at(-1)).toBe(nav.vue());
    expect(nav.vue().x).toBe(-34);
    nav.cadrer();
    expect(nav.vue().x).toBe(16);
    boite = null;
    const n = vues.length;
    nav.cadrer();
    expect(vues).toHaveLength(n);
  });

  it("montre une boîte sans bouger pour rien", () => {
    nav.cadrer();
    nav.montrer([0, 0, 10, 10]);
    expect(vues).toHaveLength(1);
    nav.zoomer(4);
    nav.montrer([0, 0, 2, 2]);
    expect(nav.vue()).toEqual({ k: 8, x: 108, y: 58 });
    retailler();
    expect(nav.vue().k).toBe(8);
  });

  it("montrer une boîte lointaine arrête de suivre la taille", () => {
    nav.cadrer();
    nav.montrer([200, 200, 210, 210]);
    const v = nav.vue();
    retailler();
    expect(nav.vue()).toBe(v);
  });

  it("la molette zoome au pointeur si la carte a le clavier, ou avec Ctrl", () => {
    nav.cadrer();
    focus = false;
    expect(molette(-100)).toBe(false);
    expect(vues).toHaveLength(1);
    expect(molette(-10, { ctrlKey: true })).toBe(true);
    expect(nav.vue().k).toBeCloseTo(2 * Math.exp(0.1), 9);
    // Le point (0, 0) du plan est sous le pointeur : il n'a pas bougé.
    expect(nav.vue().x).toBeCloseTo(16, 9);
    expect(nav.vue().y).toBeCloseTo(16, 9);
    nav.cadrer();
    focus = true;
    expect(molette(-100)).toBe(true);
    expect(nav.vue().k).toBeCloseTo(2 * Math.exp(0.2), 9);
    nav.cadrer();
    molette(50, { ctrlKey: true });
    expect(nav.vue().k).toBeCloseTo(2 * Math.exp(-0.1), 9);
    nav.cadrer();
    molette(3, { deltaMode: 1 });
    expect(nav.vue().k).toBeCloseTo(2 * Math.exp(-0.12), 9);
    retailler();
    expect(nav.vue().k).toBeLessThan(2);
  });

  it("glisser déplace, un appui sans glisser est un clic", () => {
    nav.cadrer();
    doigt("pointerdown", 36, 56);
    expect(capture).toHaveBeenCalledWith(1);
    doigt("pointermove", 40, 56);
    expect(vues).toHaveLength(1);
    doigt("pointerup", 40, 56);
    expect(o.cliquer).toHaveBeenCalledWith(10, 20, expect.any(MouseEvent));
    doigt("pointerdown", 36, 56);
    doigt("pointermove", 46, 53);
    expect(nav.vue()).toEqual({ k: 2, x: 26, y: 13 });
    doigt("pointermove", 47, 54);
    expect(nav.vue()).toEqual({ k: 2, x: 27, y: 14 });
    doigt("pointerup", 47, 54);
    doigt("pointermove", 90, 90);
    expect(nav.vue().x).toBe(27);
    expect(o.cliquer).toHaveBeenCalledTimes(1);
    retailler();
    expect(nav.vue().x).toBe(27);
  });

  it("le bouton du milieu glisse sans cliquer, le droit ne fait rien, un appui annulé non plus", () => {
    nav.cadrer();
    doigt("pointerdown", 0, 0, 1, 1);
    doigt("pointerup", 0, 0, 1, 1);
    doigt("pointerdown", 0, 0, 1, 1);
    doigt("pointermove", 10, 0);
    expect(nav.vue().x).toBe(26);
    doigt("pointerup", 10, 0, 1, 1);
    doigt("pointerdown", 0, 0, 1, 2);
    doigt("pointermove", 50, 0);
    expect(nav.vue().x).toBe(26);
    doigt("pointerup", 50, 0, 1, 2);
    doigt("pointerdown", 0, 0);
    doigt("pointercancel", 0, 0);
    doigt("pointermove", 80, 0);
    expect(nav.vue().x).toBe(26);
    expect(o.cliquer).not.toHaveBeenCalled();
  });

  it("deux doigts pincent et glissent, sans cliquer", () => {
    nav.cadrer();
    doigt("pointerdown", 16, 16, 1);
    doigt("pointerdown", 56, 16, 2);
    doigt("pointermove", 96, 16, 2);
    // L'écart double, et le milieu avance de 20.
    expect(nav.vue().k).toBe(4);
    expect(versPlan(nav.vue(), 56, 16)).toEqual([10, 0]);
    doigt("pointerup", 96, 16, 2);
    doigt("pointerup", 16, 16, 1);
    // Un second doigt posé et levé sans bouger ne clique pas.
    doigt("pointerdown", 16, 16, 1);
    doigt("pointerdown", 56, 16, 2);
    doigt("pointerup", 56, 16, 2);
    doigt("pointerup", 16, 16, 1);
    // Le milieu suit aussi vers le bas.
    nav.cadrer();
    doigt("pointerdown", 16, 16, 1);
    doigt("pointerdown", 16, 56, 2);
    doigt("pointermove", 16, 96, 2);
    expect(versPlan(nav.vue(), 16, 56)).toEqual([0, 10]);
    expect(o.cliquer).not.toHaveBeenCalled();
  });

  it("dit où passe le pointeur", () => {
    nav.cadrer();
    doigt("pointermove", 36, 56);
    expect(o.survoler).toHaveBeenLastCalledWith([10, 20]);
    doigt("pointerleave", 0, 0);
    expect(o.survoler).toHaveBeenLastCalledWith(null);
    // Les deux sont facultatifs.
    naviguer(el, { boite: () => null, dessiner: () => {} });
    doigt("pointerdown", 0, 0);
    doigt("pointermove", 1, 1);
    doigt("pointerup", 0, 0);
    doigt("pointerleave", 0, 0);
  });

  it("le clavier zoome, déplace et recadre", () => {
    nav.cadrer();
    const apres = (k: string) => {
      nav.cadrer();
      expect(touche(k), k).toBe(true);
      return nav.vue();
    };
    expect(apres("+").k).toBeCloseTo(2.8, 9);
    expect(apres("=").k).toBeCloseTo(2.8, 9);
    expect(apres("-").k).toBeCloseTo(2 / 1.4, 9);
    expect(apres("ArrowLeft")).toEqual({ k: 2, x: 76, y: 16 });
    expect(apres("ArrowRight")).toEqual({ k: 2, x: -44, y: 16 });
    expect(apres("ArrowUp")).toEqual({ k: 2, x: 16, y: 76 });
    expect(apres("ArrowDown")).toEqual({ k: 2, x: 16, y: -44 });
    retailler();
    expect(nav.vue().y).toBe(-44);
    touche("0");
    expect(nav.vue()).toEqual({ k: 2, x: 16, y: 16 });
    expect(touche("a")).toBe(false);
    for (const plus of [{ ctrlKey: true }, { metaKey: true }, { altKey: true }]) expect(touche("+", plus)).toBe(false);
    const champ = document.createElement("input");
    el.append(champ);
    expect(touche("+", {}, champ)).toBe(false);
    expect(nav.vue().k).toBe(2);
  });
});
