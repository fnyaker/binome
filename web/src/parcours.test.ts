import { beforeEach, describe, expect, it, vi } from "vitest";

import { auBout, creerParcours, entrer, suivant } from "./parcours";

describe("Tab d'un élément à l'autre", () => {
  const l = ["a", "b", "c"];
  it("va au voisin, et sort au bout", () => {
    expect([suivant(l, "a", 1), suivant(l, "b", 1), suivant(l, "c", 1)]).toEqual(["b", "c", null]);
    expect([suivant(l, "a", -1), suivant(l, "b", -1), suivant(l, "c", -1)]).toEqual([null, "a", "b"]);
  });
  it("sans départ, ou s'il a disparu, commence au bord", () => {
    expect([suivant(l, undefined, 1), suivant(l, "x", 1), suivant(l, undefined, -1)]).toEqual(["a", "a", "c"]);
    expect([suivant([], undefined, 1), suivant([], undefined, -1)]).toEqual([null, null]);
  });
});

describe("dans un élément", () => {
  const $ = (id: string) => document.getElementById(id)!;
  beforeEach(() => {
    document.body.innerHTML = `
      <div id="note"><div class="handle"><button id="n1"></button></div><button id="n2"></button><textarea id="n3"></textarea><button disabled></button></div>
      <div id="portail"><div class="handle"><button></button></div><div class="observed-tags"><button></button></div><input id="p1" /><button id="p2"></button></div>
      <div id="cadre"><div class="handle"><button id="c1"></button><button id="c2" tabindex="-1"></button></div></div>
      <div id="vide"></div>`;
  });
  const apres = (id: string) => (entrer($(id)), document.activeElement?.id);

  it("Entrée va au texte, sinon au corps, sinon à l'en-tête", () => {
    expect(apres("note")).toBe("n3");
    expect(apres("portail")).toBe("p1");
    expect(apres("cadre")).toBe("c1");
    expect(apres("vide")).toBe("c1");
  });

  it("sait quand Tab en sortirait", () => {
    expect([auBout($("note"), $("n3"), 1), auBout($("note"), $("n2"), 1), auBout($("note"), $("n1"), 1)]).toEqual([true, false, false]);
    expect([auBout($("note"), $("n1"), -1), auBout($("note"), $("n3"), -1)]).toEqual([true, false]);
    // Hors du parcours : ni disabled, ni tabindex -1.
    expect(auBout($("cadre"), $("c1"), 1)).toBe(true);
    expect(auBout($("vide"), $("c1"), 1)).toBe(false);
  });
});

describe("le parcours du canevas", () => {
  const $ = (id: string) => document.getElementById(id)!;
  let ordre: string[];
  let choisi: string | undefined;
  const ouvrir = vi.fn((id: string) => id === "b");
  const p = creerParcours({
    vue: () => $("vue"),
    bornes: () => [$("avant"), $("apres")],
    ordre: () => ordre,
    choisi: () => choisi,
    choisir: (id) => (choisi = id),
    ouvrir,
  });
  beforeEach(() => {
    ordre = ["a", "b"];
    choisi = undefined;
    ouvrir.mockClear();
    document.body.innerHTML = `
      <button id="ailleurs"></button><div class="element" tabindex="-1" id="essai"></div>
      <div id="vue"><span id="avant" tabindex="0"></span>
        <div class="element" id="b" data-id="b" tabindex="-1"></div>
        <div class="cadre" id="a" data-id="a" tabindex="-1"><button id="a1"></button><textarea id="a2"></textarea></div>
      <span id="apres" tabindex="0"></span></div>`;
    p.arriver(1);
    (document.activeElement as HTMLElement).blur();
    choisi = undefined;
  });
  const tab = (shiftKey = false) => {
    const e = new KeyboardEvent("keydown", { key: "Tab", shiftKey, cancelable: true });
    p.tab(e);
    return [document.activeElement!.id, e.defaultPrevented];
  };

  it("arrive à l'élément choisi, sinon au premier ou au dernier", () => {
    p.arriver(1);
    expect([document.activeElement!.id, choisi]).toEqual(["a", "a"]);
    p.arriver(-1);
    expect(document.activeElement!.id).toBe("a");
    choisi = undefined;
    p.arriver(-1);
    expect(document.activeElement!.id).toBe("b");
    ordre = [];
    choisi = undefined;
    p.arriver(1);
    expect(document.activeElement!.id).toBe("b");
  });

  it("passe au suivant ; au bout, le navigateur sort de la borne", () => {
    p.arriver(1);
    expect(tab()).toEqual(["b", true]);
    expect(choisi).toBe("b");
    expect(tab()).toEqual(["apres", false]);
    // La borne ne renvoie pas dedans ce qui sort, une fois seulement.
    p.arriver(-1);
    expect(document.activeElement!.id).toBe("apres");
    p.arriver(-1);
    expect(document.activeElement!.id).toBe("b");
    expect(tab(true)).toEqual(["a", true]);
    expect(tab(true)).toEqual(["avant", false]);
    p.arriver(1);
  });

  it("dans un élément, le navigateur avance ; au bout, on passe au suivant", () => {
    $("a1").focus();
    expect(tab()).toEqual(["a1", false]);
    expect(tab(true)).toEqual(["a", true]);
    $("a2").focus();
    expect(tab(true)).toEqual(["a2", false]);
    expect(tab()).toEqual(["b", true]);
    $("a2").focus();
    $("a").insertAdjacentHTML("beforeend", '<i class="menu-volet"></i>');
    expect(tab()).toEqual(["a2", false]);
  });

  it("sans focus, part de l'élément choisi à la souris ; ailleurs, il laisse faire", () => {
    expect(tab()).toEqual(["", false]);
    choisi = "a";
    expect(tab()).toEqual(["b", true]);
    for (const id of ["ailleurs", "essai"]) {
      $(id).focus();
      expect(tab()).toEqual([id, false]);
    }
    (document.activeElement as HTMLElement).blur();
    document.body.insertAdjacentHTML("beforeend", '<div role="dialog"></div>');
    expect(tab()).toEqual(["", false]);
  });

  it("Entrée entre dans l'élément, ou ouvre son sous-canevas", () => {
    $("a").focus();
    expect([p.entrer(), document.activeElement!.id]).toEqual([true, "a2"]);
    expect(p.entrer()).toBe(false);
    $("b").focus();
    expect([p.entrer(), document.activeElement!.id]).toEqual([true, "b"]);
    expect(ouvrir.mock.calls).toEqual([["a"], ["b"]]);
    $("essai").focus();
    expect(p.entrer()).toBe(false);
  });
});
