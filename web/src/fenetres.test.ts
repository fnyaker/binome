import { afterEach, describe, expect, it, vi } from "vitest";

import { boucler, empiler } from "./fenetres";

const touche = (key: string, init: KeyboardEventInit = {}) => {
  const e = new KeyboardEvent("keydown", { key, cancelable: true, bubbles: true, ...init });
  window.dispatchEvent(e);
  return e;
};

describe("empiler", () => {
  it("Échap ferme la fenêtre du dessus, et elle seule", () => {
    const [dessous, dessus] = [vi.fn(), vi.fn()];
    const a = empiler(dessous);
    const b = empiler(dessus);
    expect(touche("Escape").defaultPrevented).toBe(true);
    expect([dessous.mock.calls.length, dessus.mock.calls.length]).toEqual([0, 1]);
    b();
    touche("Escape");
    expect([dessous.mock.calls.length, dessus.mock.calls.length]).toEqual([1, 1]);
    a();
    expect(touche("Escape").defaultPrevented).toBe(false);
    expect(dessous).toHaveBeenCalledTimes(1);
  });

  it("une fenêtre du dessous qui part la première laisse celle du dessus", () => {
    const [dessous, dessus] = [vi.fn(), vi.fn()];
    const a = empiler(dessous);
    const b = empiler(dessus);
    a();
    a();
    touche("Escape");
    expect(dessous).not.toHaveBeenCalled();
    expect(dessus).toHaveBeenCalledTimes(1);
    b();
  });

  it("laisse les autres touches, et un Échap déjà pris (menu ouvert dans la fenêtre)", () => {
    const fermer = vi.fn();
    const fin = empiler(fermer);
    expect(touche("Enter").defaultPrevented).toBe(false);
    const pris = new KeyboardEvent("keydown", { key: "Escape", cancelable: true });
    pris.preventDefault();
    window.dispatchEvent(pris);
    expect(fermer).not.toHaveBeenCalled();
    fin();
  });
});

describe("boucler", () => {
  afterEach(() => (document.body.innerHTML = ""));
  const cadre = (html: string) => {
    document.body.innerHTML = `<button id="hors">x</button><div id="c" tabindex="-1">${html}</div>`;
    return document.getElementById("c")!;
  };
  const tab = (shiftKey = false) => new KeyboardEvent("keydown", { key: "Tab", shiftKey, cancelable: true });
  const actif = () => document.activeElement?.id;

  it("Tab tourne dans la fenêtre, dans les deux sens", () => {
    const c = cadre('<button id="a">a</button><button disabled id="d">d</button><input id="b"><input id="z" tabindex="-1">');
    document.getElementById("b")!.focus();
    const e = tab();
    boucler(c, e);
    expect([actif(), e.defaultPrevented]).toEqual(["a", true]);
    boucler(c, tab(true));
    expect(actif()).toBe("b");
    const autre = new KeyboardEvent("keydown", { key: "a", cancelable: true });
    boucler(c, autre);
    expect([actif(), autre.defaultPrevented]).toEqual(["b", false]);
  });

  it("au milieu, le navigateur fait son travail", () => {
    const c = cadre('<button id="a">a</button><button id="m">m</button><button id="b">b</button>');
    document.getElementById("m")!.focus();
    for (const e of [tab(), tab(true), new KeyboardEvent("keydown", { key: "a", cancelable: true })]) {
      boucler(c, e);
      expect([actif(), e.defaultPrevented]).toEqual(["m", false]);
    }
  });

  it("depuis le cadre lui-même, Maj+Tab va au dernier ; sans rien à atteindre, le focus reste", () => {
    const c = cadre('<button id="a">a</button><button id="m">m</button><button id="b">b</button>');
    c.focus();
    const avant = tab();
    boucler(c, avant);
    expect([actif(), avant.defaultPrevented]).toEqual(["c", false]);
    boucler(c, tab(true));
    expect(actif()).toBe("b");
    const vide = cadre("<p>rien</p>");
    vide.focus();
    const e = tab();
    boucler(vide, e);
    expect([actif(), e.defaultPrevented]).toEqual(["c", true]);
  });
});
