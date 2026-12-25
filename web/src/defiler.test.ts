import { afterEach, describe, expect, it } from "vitest";

import { peutDefiler } from "./defiler";

/** Un élément de 100 × 100 dont le contenu fait `l` × `h`, défilé de (x, y). */
function boite(balise: string, style: string, { l = 100, h = 100, x = 0, y = 0 } = {}, parent: Element = document.body) {
  const e = document.createElement(balise);
  e.setAttribute("style", style);
  for (const [nom, valeur] of Object.entries({ clientWidth: 100, clientHeight: 100, scrollWidth: l, scrollHeight: h, scrollLeft: x, scrollTop: y }))
    Object.defineProperty(e, nom, { value: valeur, configurable: true });
  parent.append(e);
  return e;
}

afterEach(() => (document.body.innerHTML = ""));

describe("peutDefiler", () => {
  it("vers le bas tant qu'il reste de quoi lire, vers le haut une fois descendu", () => {
    const haut = boite("div", "overflow-y: auto", { h: 300 });
    expect(peutDefiler(haut, null, 0, 5)).toBe(true);
    expect(peutDefiler(haut, null, 0, -5)).toBe(false);
    const bas = boite("div", "overflow-y: scroll", { h: 300, y: 200 });
    expect(peutDefiler(bas, null, 0, 5)).toBe(false);
    expect(peutDefiler(bas, null, 0, -5)).toBe(true);
    // Sans mouvement, rien à faire défiler.
    expect(peutDefiler(haut, null, 0, 0)).toBe(false);
    expect(peutDefiler(bas, null, 0, 0)).toBe(false);
    expect(peutDefiler(boite("div", "overflow-y: auto", { h: 300, y: 199 }), null, 0, 5)).toBe(false);
    // Un reste de moins d'un pixel (zoom du navigateur) n'est pas à lire.
    expect(peutDefiler(boite("div", "overflow-y: auto", { h: 300, y: 199.5 }), null, 0, 5)).toBe(false);
  });

  it("suit l'axe dominant du geste", () => {
    const large = boite("div", "overflow-x: auto; overflow-y: hidden", { l: 300, x: 50 });
    expect(peutDefiler(large, null, 9, 2)).toBe(true);
    expect(peutDefiler(large, null, -9, 2)).toBe(true);
    expect(peutDefiler(large, null, 2, 9)).toBe(false);
    // En diagonale parfaite, la hauteur d'abord.
    expect(peutDefiler(boite("div", "overflow: auto", { h: 300 }), null, 9, 9)).toBe(true);
    expect(peutDefiler(boite("div", "overflow-x: auto", { l: 300 }), null, -9, 0)).toBe(false);
    expect(peutDefiler(boite("div", "overflow-x: auto", { l: 300, x: 200 }), null, 9, 0)).toBe(false);
  });

  it("ne compte pas ce qui ne défile pas, ni au-delà de la limite", () => {
    expect(peutDefiler(boite("div", "overflow: hidden", { h: 300 }), null, 0, 5)).toBe(false);
    expect(peutDefiler(boite("div", "", { h: 300 }), null, 0, 5)).toBe(false);
    const vue = boite("div", "overflow: auto", { h: 300 });
    const dedans = boite("div", "", {}, vue);
    expect(peutDefiler(dedans, null, 0, 5)).toBe(true);
    expect(peutDefiler(dedans, vue, 0, 5)).toBe(false);
    expect(peutDefiler(null, null, 0, 5)).toBe(false);
  });

  it("un champ de texte défile sans le dire", () => {
    expect(peutDefiler(boite("textarea", "", { h: 300 }), null, 0, 5)).toBe(true);
    expect(peutDefiler(boite("textarea", "overflow: hidden", { h: 300 }), null, 0, 5)).toBe(false);
  });

  it("la page elle-même défile, sauf si elle le refuse", () => {
    const page = document.documentElement;
    const poser = (h: number) => {
      for (const [nom, valeur] of Object.entries({ clientHeight: 100, scrollHeight: h, scrollTop: 0 }))
        Object.defineProperty(page, nom, { value: valeur, configurable: true });
    };
    poser(300);
    const dedans = boite("div", "");
    expect(peutDefiler(dedans, null, 0, 5)).toBe(true);
    page.setAttribute("style", "overflow: hidden");
    expect(peutDefiler(dedans, null, 0, 5)).toBe(false);
    page.setAttribute("style", "overflow: clip");
    expect(peutDefiler(dedans, null, 0, 5)).toBe(false);
    page.removeAttribute("style");
    poser(100);
    expect(peutDefiler(dedans, null, 0, 5)).toBe(false);
  });
});
