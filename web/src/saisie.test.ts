import { afterEach, describe, expect, it, vi } from "vitest";

import { champActif, clavierLibre, ecrit } from "./saisie";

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
    for (const ouvert of ['<div role="dialog"></div>', '<ul role="menu"></ul>', '<div class="menu-volet"></div>', '<section class="temps"></section>']) {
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

describe("l'humain est en train d'écrire", () => {
  it("dans un champ qui a déjà un texte, tapé à l'instant", () => {
    for (const champ of ['<input value="a" data-ici>', "<textarea data-ici>a</textarea>", '<div contenteditable="true" tabindex="0" data-ici>a</div>']) {
      poser(champ);
      expect(ecrit(1000, 1000 + 14_999), champ).toBe(true);
      expect(ecrit(1000, 1000 + 15_000), champ).toBe(false);
    }
  });
  it("pas dans un champ vide : son message vient de partir", () => {
    for (const champ of ["<textarea data-ici></textarea>", '<input value="  " data-ici>', '<div contenteditable="true" tabindex="0" data-ici></div>']) {
      poser(champ);
      expect(ecrit(1000, 1001), champ).toBe(false);
    }
  });
  it("ni hors d'un champ", () => {
    poser("<button data-ici>Ajouter</button>");
    expect(ecrit(1000, 1001)).toBe(false);
  });
});
