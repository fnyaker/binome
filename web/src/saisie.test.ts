import { afterEach, describe, expect, it, vi } from "vitest";

import { champActif, clavierLibre } from "./saisie";

const poser = (html: string) => {
  document.body.innerHTML = html;
  document.querySelector<HTMLElement>("[data-ici]")?.focus();
};
afterEach(() => poser(""));

describe("à qui vont les touches", () => {
  it("à un champ qui a le focus", () => {
    for (const champ of ["<input data-ici>", "<textarea data-ici></textarea>", "<select data-ici></select>", '<div contenteditable="true" tabindex="0" data-ici></div>']) {
      poser(champ);
      expect([champActif(), clavierLibre()], champ).toEqual([true, false]);
    }
  });

  it("à une fenêtre, un menu ou un volet ouverts, même sans champ", () => {
    for (const ouvert of ['<div role="dialog"></div>', '<ul role="menu"></ul>', '<div class="menu-volet"></div>']) {
      poser(ouvert);
      expect([champActif(), clavierLibre()], ouvert).toEqual([false, false]);
    }
  });

  it("sinon au projet, un bouton focalisé compris", () => {
    poser("<input><button data-ici>Ajouter</button>");
    expect([champActif(), clavierLibre()]).toEqual([false, true]);
    // Une page qui change n'a parfois aucun élément actif.
    const actif = vi.spyOn(document, "activeElement", "get").mockReturnValue(null);
    expect(champActif()).toBe(false);
    actif.mockRestore();
  });
});
