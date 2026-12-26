import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { dessiner, expliquerMermaid } from "./dessinMermaid";

describe("une erreur de Mermaid se dit en français", () => {
  it("avec sa ligne et son extrait", () => {
    expect(expliquerMermaid(new Error("Error at line 3, column 5: Expecting 'X'\nA -->\n----^\nautre"))).toBe(
      "Erreur à la ligne 3, colonne 5 :\nA -->\n----^\nMermaid dit : Expecting 'X'",
    );
    expect(expliquerMermaid(new Error("Parse error on line 2:\nA --\n---^\nExpecting"))).toBe("Erreur à la ligne 2 :\nA --\n---^");
  });
  it("loin dans le texte aussi, et seulement quand le message commence ainsi", () => {
    expect(expliquerMermaid(new Error(" Error at line 12, column 34: X\na"))).toBe("Erreur à la ligne 12, colonne 34 :\na\nMermaid dit : X");
    expect(expliquerMermaid(new Error("Oh. Error at line 1, column 2: X\na"))).toMatch(/^Ce diagramme ne se dessine pas/);
  });
  it("sans genre de diagramme, dit quoi écrire", () => {
    expect(expliquerMermaid(new Error("No diagram type detected matching given configuration for text: a"))).toMatch(/^La première ligne doit dire/);
  });
  it("et le reste, tel que Mermaid le dit", () => {
    expect(expliquerMermaid("boum")).toBe("Ce diagramme ne se dessine pas. Mermaid dit : boum");
    expect(expliquerMermaid(undefined)).toBe("Ce diagramme ne se dessine pas. Mermaid dit : undefined");
  });
});

describe("dessiner", () => {
  /** Chaque jeton de couleur donne un pixel à lui. */
  const jetons: string[] = [];
  const pixel = (jeton: string) => {
    if (!jetons.includes(jeton)) jetons.push(jeton);
    return [jetons.indexOf(jeton) + 1, 0, 255, 255];
  };
  const couleur = (jeton: string) => `#${(jetons.indexOf(jeton) + 1).toString(16).padStart(2, "0")}00ff`;
  const mermaid = { initialize: vi.fn(), render: vi.fn() };
  const SVG = '<svg viewBox="0 0 99.2 40.5" style="max-width: 99px;"><g></g></svg>';
  let scripts: HTMLScriptElement[];

  beforeEach(() => {
    scripts = [];
    vi.spyOn(document.head, "append").mockImplementation((s) => void scripts.push(s as HTMLScriptElement));
    vi.spyOn(window, "getComputedStyle").mockImplementation((e) => {
      const temoin = e as HTMLElement;
      // Hors de la page, un élément n'a pas de couleur ; dedans, il ne se montre pas.
      const la = temoin.tagName === "I" && temoin.isConnected && temoin.hidden;
      return { color: la ? (temoin.dataset.jeton ?? "") : "" } as CSSStyleDeclaration;
    });
    const toile = { fillStyle: "", vu: "", clearRect: () => (toile.vu = ""), fillRect: () => (toile.vu ||= toile.fillStyle), getImageData: () => ({ data: pixel(toile.vu) }) };
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(((genre: string, o: unknown) => {
      expect([genre, o]).toEqual(["2d", { willReadFrequently: true }]);
      return toile;
    }) as never);
    // Le DOM des tests refuse `var()` : on retient le jeton demandé.
    vi.spyOn(HTMLElement.prototype, "style", "get").mockImplementation(function (this: HTMLElement) {
      const e = this;
      return { set color(c: string) { e.dataset.jeton = /^var\(--(.+)\)$/.exec(c)?.[1] ?? ""; } } as unknown as CSSStyleDeclaration;
    });
    (window as unknown as { mermaid: unknown }).mermaid = mermaid;
    mermaid.render.mockReset().mockResolvedValue({ svg: SVG });
  });
  afterEach(() => vi.restoreAllMocks());

  it("l'outil qui ne se charge pas se dit, puis se réessaie", async () => {
    const rate = dessiner("flowchart LR");
    expect(scripts.map((s) => [s.tagName, s.getAttribute("src")])).toEqual([["SCRIPT", "/bibliotheques/mermaid.js"]]);
    const retirer = vi.spyOn(scripts[0], "remove");
    scripts[0].onerror!("");
    await expect(rate).rejects.toThrow("L'outil de dessin ne s'est pas chargé. Recharge la page.");
    expect(retirer).toHaveBeenCalled();
    const dessin = dessiner("flowchart LR");
    expect(scripts).toHaveLength(2);
    scripts[1].onload!(new Event("load"));
    await dessin;
    await dessiner("flowchart TD");
    expect(scripts).toHaveLength(2);
    const ids = mermaid.render.mock.calls.map(([id]) => id as string);
    expect(ids[0]).toMatch(/^dessin-fichier-\d+$/);
    expect(ids[1]).not.toBe(ids[0]);
    expect(mermaid.render.mock.calls[1][1]).toBe("flowchart TD");
  });

  it("dans les couleurs du thème, sans HTML ni script", async () => {
    await dessiner("pie");
    expect(document.querySelector("i")).toBeNull();
    const police = "system-ui, sans-serif";
    const s = [1, 2, 3, 4, 5, 6, 7, 8];
    expect(mermaid.initialize).toHaveBeenLastCalledWith({
      startOnLoad: false,
      securityLevel: "strict",
      suppressErrorRendering: true,
      theme: "base",
      fontFamily: police,
      htmlLabels: false,
      flowchart: { htmlLabels: false },
      themeVariables: {
        fontFamily: police,
        fontSize: "14px",
        background: couleur("surface-1"),
        primaryColor: couleur("surface-2"),
        primaryTextColor: couleur("text"),
        primaryBorderColor: couleur("line-strong"),
        secondaryColor: couleur("surface-1"),
        tertiaryColor: couleur("surface-1"),
        lineColor: couleur("text-dim"),
        textColor: couleur("text"),
        noteBkgColor: couleur("surface-2"),
        noteTextColor: couleur("text"),
        noteBorderColor: couleur("line-strong"),
        errorBkgColor: couleur("surface-2"),
        errorTextColor: couleur("danger"),
        ...Object.fromEntries(s.flatMap((i) => [[`pie${i}`, couleur(`serie-${i}`)], [`git${i - 1}`, couleur(`serie-${i}`)]])),
      },
    });
    expect(jetons).not.toContain("");
  });

  it("le dessin sort à sa vraie taille", async () => {
    const lu = new DOMParser().parseFromString(await dessiner("a"), "text/html").querySelector("svg")!;
    expect([lu.getAttribute("width"), lu.getAttribute("height")]).toEqual(["100", "41"]);
    expect(lu.getAttribute("style") ?? "").not.toContain("99px");
  });

  it("un texte faux dit pourquoi, et ne laisse rien dans la page", async () => {
    mermaid.render.mockImplementation(async (id: string) => {
      const essai = document.createElement("div");
      essai.id = `d${id}`;
      document.body.append(essai);
      throw new Error("boum");
    });
    await expect(dessiner("a")).rejects.toThrow("Mermaid dit : boum");
    expect(document.querySelector("[id^=ddessin]")).toBeNull();
    mermaid.render.mockRejectedValue(new Error("encore"));
    await expect(dessiner("a")).rejects.toThrow("Mermaid dit : encore");
  });
});
