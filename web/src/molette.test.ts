import { beforeEach, describe, expect, it } from "vitest";

import { SUITE_MS } from "./defiler";
import { type Molette, creerMolette, depuisCadre, estCran } from "./molette";

const ev = (m: Partial<Molette>): Molette => ({ deltaMode: 0, deltaX: 0, deltaY: 0, ctrlKey: false, metaKey: false, ...m });
/** Une molette de souris : un cran. */
const cran = (deltaY: number) => ev({ deltaY, wheelDeltaY: -Math.sign(deltaY) * 120 });
/** Deux doigts qui glissent sur le touchpad. */
const glisse = (deltaX: number, deltaY: number) => ev({ deltaX, deltaY, wheelDeltaY: -3 * deltaY });

describe("estCran", () => {
  it("reconnaît la molette d'une souris", () => {
    expect(estCran(cran(120))).toBe(true);
    expect(estCran(cran(-100))).toBe(true);
    expect(estCran(ev({ deltaY: 53.33, wheelDeltaY: -240 }))).toBe(true);
    // Firefox compte en lignes, ou en pages.
    expect(estCran(ev({ deltaMode: 1, deltaY: 3 }))).toBe(true);
    expect(estCran(ev({ deltaMode: 2, deltaY: 1 }))).toBe(true);
    // Sans `wheelDelta` : un grand pas entier.
    expect(estCran(ev({ deltaY: -50 }))).toBe(true);
  });

  it("reconnaît les doigts sur le touchpad", () => {
    expect(estCran(glisse(0, 4))).toBe(false);
    expect(estCran(glisse(0, -49))).toBe(false);
    expect(estCran(glisse(3, 0))).toBe(false);
    expect(estCran(ev({ deltaX: 2, deltaY: 120, wheelDeltaY: -120 }))).toBe(false);
    expect(estCran(ev({ deltaY: 62.5, wheelDeltaY: -187 }))).toBe(false);
    expect(estCran(ev({ deltaY: 4, wheelDeltaY: 0 }))).toBe(false);
  });
});

describe("le geste d'un événement molette", () => {
  let t: number;
  let molette: ReturnType<typeof creerMolette>;
  beforeEach(() => {
    t = 1000;
    molette = creerMolette(() => t);
  });
  const lire = (m: Molette, mode: "auto" | "souris" | "touchpad" = "auto", champ = false) => molette(m, mode, () => champ);
  const zoom = (facteur: number) => ({ sorte: "zoom", facteur: expect.closeTo(facteur, 6) });

  it("un cran de souris zoome, comme avant", () => {
    expect(lire(cran(120))).toEqual(zoom(Math.exp(-0.18)));
    expect(lire(cran(-100))).toEqual(zoom(Math.exp(0.15)));
  });

  it("le tout premier événement ouvre un geste, avec sa propre horloge aussi", () => {
    expect(creerMolette(() => 0)(cran(120), "auto", () => false).sorte).toBe("zoom");
    expect(creerMolette()(cran(120), "auto", () => false).sorte).toBe("zoom");
  });

  it("des lignes et des pages se comptent en pixels", () => {
    expect(lire(ev({ deltaMode: 1, deltaY: 3 }))).toEqual(zoom(Math.exp(-48 * 0.0015)));
    t += SUITE_MS;
    expect(lire(ev({ deltaMode: 2, deltaY: 1 }))).toEqual(zoom(Math.exp(-400 * 0.0015)));
    expect(lire(ev({ deltaMode: 1, deltaX: 2, deltaY: 3 }), "touchpad")).toEqual({ sorte: "vue", dx: 32, dy: 48 });
  });

  it("deux doigts déplacent la vue dans les deux sens", () => {
    expect(lire(glisse(3, -4))).toEqual({ sorte: "vue", dx: 3, dy: -4 });
  });

  it("pincer (le navigateur ajoute Ctrl) zoome à la mesure des doigts", () => {
    expect(lire(ev({ ctrlKey: true, deltaY: -10 }))).toEqual(zoom(Math.exp(0.1)));
    expect(lire(ev({ metaKey: true, deltaY: 10 }))).toEqual(zoom(Math.exp(-0.1)));
  });

  it("Ctrl et la molette d'une souris ne sautent pas d'un bout à l'autre", () => {
    expect(lire(ev({ ctrlKey: true, deltaY: 120 }))).toEqual(zoom(Math.exp(-0.25)));
    expect(lire(ev({ ctrlKey: true, deltaY: -120 }), "touchpad")).toEqual(zoom(Math.exp(0.25)));
  });

  it("un geste commencé aux doigts le reste, même sur un à-coup qui ressemble à un cran", () => {
    lire(glisse(0, 4));
    t += SUITE_MS - 1;
    expect(lire(glisse(0, 60))).toEqual({ sorte: "vue", dx: 0, dy: 60 });
    // Après une pause, c'est un nouveau geste.
    t += SUITE_MS;
    expect(lire(cran(100)).sorte).toBe("zoom");
  });

  it("un premier à-coup pris pour un cran est rattrapé par la suite du geste", () => {
    expect(lire(ev({ deltaY: 60 })).sorte).toBe("zoom");
    t += 16;
    expect(lire(glisse(0, 8))).toEqual({ sorte: "vue", dx: 0, dy: 8 });
    t += 16;
    expect(lire(ev({ deltaY: 70 }))).toEqual({ sorte: "vue", dx: 0, dy: 70 });
  });

  it("le réglage de l'appareil passe devant la détection", () => {
    expect(lire(cran(120), "touchpad")).toEqual({ sorte: "vue", dx: 0, dy: 120 });
    expect(lire(glisse(3, 4), "souris")).toEqual(zoom(Math.exp(-0.006)));
  });

  it("commencé sur un texte qui défile, le geste le fait défiler jusqu'au bout sans pousser la vue", () => {
    expect(lire(glisse(0, 4), "auto", true)).toEqual({ sorte: "champ" });
    t += 16;
    expect(lire(glisse(0, 4), "auto", false)).toEqual({ sorte: "rien" });
    t += SUITE_MS;
    expect(lire(glisse(0, 4), "auto", false).sorte).toBe("vue");
    // Parti du fond, il continue de pousser la vue par-dessus un texte.
    t += 16;
    expect(lire(glisse(0, 4), "auto", true).sorte).toBe("vue");
  });

  it("un pincement n'interrompt pas le geste en cours et n'en ouvre pas un", () => {
    lire(glisse(0, 4), "auto", true);
    t += 16;
    expect(lire(ev({ ctrlKey: true, deltaY: -5 }), "auto", true).sorte).toBe("zoom");
  });
});

describe("depuisCadre", () => {
  it("place le pointeur d'une carte dans la page, à l'échelle du canevas", () => {
    const rect = { left: 100, top: 50, width: 200, height: 100 };
    expect(depuisCadre({ x: 40, y: 20 }, rect, 400)).toEqual({ clientX: 120, clientY: 60 });
    // Jamais hors du cadre.
    expect(depuisCadre({ x: -50, y: 9999 }, rect, 400)).toEqual({ clientX: 100, clientY: 150 });
    expect(depuisCadre({ x: 40, y: 20 }, rect, 0)).toEqual({ clientX: 140, clientY: 70 });
  });
});
