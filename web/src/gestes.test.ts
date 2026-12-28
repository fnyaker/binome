import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { APPUI_LONG_MS, type Camera, SEUIL_PX, creerGestes, pincer, toutVoir, zoomer } from "./gestes";

const monde = (c: Camera, x: number, y: number) => ({ x: (x - c.x) / c.z, y: (y - c.y) / c.z });

describe("zoomer", () => {
  it("garde sous le point visé ce qui s'y trouvait", () => {
    const c = { x: 80, y: 40, z: 1 };
    const d = zoomer(c, 200, 100, 2);
    expect(d).toEqual({ z: 2, x: -40, y: -20 });
    expect(monde(d, 200, 100)).toEqual(monde(c, 200, 100));
  });

  it("borne le zoom", () => {
    expect(zoomer({ x: 0, y: 0, z: 1 }, 0, 0, 9).z).toBe(3);
    expect(zoomer({ x: 0, y: 0, z: 1 }, 0, 0, 0.01).z).toBe(0.2);
    expect(zoomer({ x: 0, y: 0, z: 1 }, 0, 0, 0.01, 0.1).z).toBe(0.1);
  });
});

describe("pincer", () => {
  it("écarter les doigts deux fois plus double le zoom autour de leur milieu", () => {
    const c = { x: 10, y: 20, z: 0.5 };
    const d = pincer(c, [{ x: 100, y: 100 }, { x: 200, y: 100 }], [{ x: 50, y: 150 }, { x: 250, y: 150 }]);
    expect(d.z).toBe(1);
    // Le point sous le milieu des doigts (150, 100) les suit en (150, 150).
    expect(monde(d, 150, 150)).toEqual(monde(c, 150, 100));
  });

  it("deux doigts au même point ne font pas un zoom infini", () => {
    const p = { x: 5, y: 5 };
    expect(pincer({ x: 0, y: 0, z: 1 }, [p, p], [p, { x: 9, y: 5 }]).z).toBe(3);
    expect(pincer({ x: 0, y: 0, z: 1 }, [p, p], [p, p])).toEqual({ x: 0, y: 0, z: 1 });
  });
});

describe("toutVoir", () => {
  it("cadre tous les éléments, avec une marge, au centre", () => {
    const c = toutVoir([{ x: 0, y: 0, w: 400, h: 100 }, { x: 600, y: 300, w: 200, h: 100 }], 432, 632);
    // 800 de large dans 432 − 2 × 16 : une échelle de 0,5.
    expect(c).toEqual({ z: 0.5, x: 16, y: 216 });
  });

  it("suit la hauteur quand c'est elle qui manque, et n'agrandit jamais", () => {
    expect(toutVoir([{ x: -100, y: 0, w: 100, h: 800 }], 432, 432)).toEqual({ z: 0.5, x: 241, y: 16 });
    expect(toutVoir([{ x: 0, y: 100, w: 800, h: 100 }], 432, 432)).toEqual({ z: 0.5, x: 16, y: 141 });
    expect(toutVoir([{ x: 100, y: 50, w: 100, h: 100 }], 400, 600)).toEqual({ z: 1, x: 50, y: 200 });
  });

  it("ne descend pas sous un dixième", () => {
    expect(toutVoir([{ x: 0, y: 0, w: 100000, h: 10 }], 400, 600).z).toBe(0.1);
  });

  it("sans élément, ou sans place, revient à la vue de départ", () => {
    expect(toutVoir([], 400, 600)).toEqual({ x: 80, y: 80, z: 1 });
    expect(toutVoir([{ x: 0, y: 0, w: 10, h: 10 }], 0, 0)).toEqual({ x: 80, y: 80, z: 1 });
  });
});

describe("les gestes au doigt", () => {
  let cam: Camera;
  let pris: string[];
  let bouges: [number, number][];
  let finis: number;
  const gestes = () =>
    creerGestes({
      camera: () => cam,
      poserCamera: (c) => (cam = c),
      saisir: (id) => {
        pris.push(id);
        return { bouger: (dx, dy) => bouges.push([dx, dy]), finir: () => finis++ };
      },
    });

  beforeEach(() => {
    vi.useFakeTimers();
    cam = { x: 0, y: 0, z: 1 };
    [pris, bouges, finis] = [[], [], 0];
  });
  afterEach(() => vi.useRealTimers());

  it("un doigt déplace la vue, même parti d'un élément, sans le saisir", () => {
    const g = gestes();
    g.poser(1, { x: 10, y: 10 }, "note", false);
    g.bouger(1, { x: 10 + SEUIL_PX, y: 10 });
    expect(cam).toEqual({ x: 0, y: 0, z: 1 }); // un tremblement n'est pas un geste
    g.bouger(1, { x: 60, y: 30 });
    expect(cam).toEqual({ x: 50, y: 20, z: 1 });
    g.bouger(1, { x: 12, y: 10 });
    expect(cam).toEqual({ x: 2, y: 0, z: 1 });
    vi.advanceTimersByTime(APPUI_LONG_MS * 2);
    expect(pris).toEqual([]);
    g.lever(1);
    g.bouger(1, { x: 500, y: 500 });
    expect(cam).toEqual({ x: 2, y: 0, z: 1 });
    expect(finis).toBe(0);
  });

  it("un appui long saisit l'élément, que le doigt déplace ensuite", () => {
    const g = gestes();
    g.poser(1, { x: 10, y: 10 }, "note", false);
    vi.advanceTimersByTime(APPUI_LONG_MS - 1);
    expect(pris).toEqual([]);
    g.bouger(1, { x: 12, y: 10 });
    vi.advanceTimersByTime(1);
    expect(pris).toEqual(["note"]);
    g.bouger(1, { x: 13, y: 30 });
    expect(bouges).toEqual([[1, 20]]);
    expect(cam).toEqual({ x: 0, y: 0, z: 1 });
    g.lever(1);
    expect(finis).toBe(1);
  });

  it("une page figée ne prend pas un geste vif pour un appui long", () => {
    const g = gestes();
    // Le minuteur sonne en retard, avant les mouvements qui attendaient leur tour.
    g.poser(1, { x: 50, y: 50 }, "a", false);
    vi.setSystemTime(Date.now() + 101);
    vi.advanceTimersByTime(APPUI_LONG_MS);
    g.bouger(1, { x: 90, y: 50 });
    vi.advanceTimersByTime(1000);
    expect(pris).toEqual([]);
    g.lever(1);
    // Le doigt qui ne bouge vraiment pas saisit, un peu plus tard.
    g.poser(1, { x: 50, y: 50 }, "a", false);
    vi.setSystemTime(Date.now() + 101);
    vi.advanceTimersByTime(APPUI_LONG_MS + 99);
    expect(pris).toEqual([]);
    vi.advanceTimersByTime(1);
    expect(pris).toEqual(["a"]);
    g.lever(1);
    // Un minuteur à peine en retard, lui, ne fait pas attendre.
    g.poser(1, { x: 50, y: 50 }, "b", false);
    vi.setSystemTime(Date.now() + 100);
    vi.advanceTimersByTime(APPUI_LONG_MS);
    expect(pris).toEqual(["a", "b"]);
  });

  it("un appui bref ne saisit rien", () => {
    const g = gestes();
    g.poser(1, { x: 10, y: 10 }, "note", false);
    g.lever(1);
    vi.advanceTimersByTime(APPUI_LONG_MS);
    expect(pris).toEqual([]);
  });

  it("un appui long sur le fond ne saisit rien, et la vue se déplace encore", () => {
    const g = gestes();
    g.poser(1, { x: 0, y: 0 }, null, false);
    vi.advanceTimersByTime(APPUI_LONG_MS);
    g.bouger(1, { x: 40, y: 0 });
    expect(pris).toEqual([]);
    expect(cam.x).toBe(40);
  });

  it("choisi par « Déplacer », l'élément suit le doigt tout de suite", () => {
    const g = gestes();
    g.poser(1, { x: 0, y: 0 }, "note", true);
    g.bouger(1, { x: 4, y: 5 });
    expect(pris).toEqual(["note"]);
    expect(bouges).toEqual([[4, 5]]);
    vi.advanceTimersByTime(APPUI_LONG_MS);
    expect(pris).toEqual(["note"]);
  });

  it("deux doigts zooment, sans saisir l'élément sous le premier", () => {
    const g = gestes();
    g.poser(1, { x: 100, y: 100 }, "note", false);
    g.poser(2, { x: 200, y: 100 }, "note", false);
    vi.advanceTimersByTime(APPUI_LONG_MS);
    g.bouger(2, { x: 300, y: 100 });
    expect(cam.z).toBe(2);
    expect(pris).toEqual([]);
    // Un troisième doigt ne change rien.
    g.poser(3, { x: 0, y: 0 }, null, false);
    g.bouger(3, { x: 50, y: 50 });
    expect(cam.z).toBe(2);
    g.lever(3);
    // Le doigt qui reste déplace la vue, sans saut.
    const avant = cam;
    g.lever(1);
    expect(cam).toEqual(avant);
    g.bouger(2, { x: 320, y: 100 });
    expect(cam).toEqual({ ...avant, x: avant.x + 20 });
  });

  it("un pincement en vue lointaine descend jusqu'à un dixième", () => {
    const g = gestes();
    g.poser(1, { x: 0, y: 0 }, null, false);
    g.poser(2, { x: 1000, y: 0 }, null, false);
    g.bouger(2, { x: 10, y: 0 });
    expect(cam.z).toBe(0.1);
  });

  it("un second doigt n'interrompt pas l'élément qu'on déplace", () => {
    const g = gestes();
    g.poser(1, { x: 0, y: 0 }, "note", true);
    g.poser(2, { x: 100, y: 0 }, null, false);
    g.bouger(2, { x: 200, y: 0 });
    expect(cam).toEqual({ x: 0, y: 0, z: 1 });
    expect(bouges).toEqual([]);
    g.lever(2);
    g.bouger(1, { x: 6, y: 0 });
    expect(bouges).toEqual([[6, 0]]);
    g.lever(1);
    expect(finis).toBe(1);
  });

  it("dit si un geste vient d'avoir lieu : l'appui qui le finit ne choisit rien", () => {
    const g = gestes();
    expect(g.aBouge()).toBe(false);
    g.poser(1, { x: 0, y: 0 }, "note", false);
    g.lever(1);
    expect(g.aBouge()).toBe(false);
    // Tenir un élément sans le bouger, ou poser deux doigts, est déjà un geste.
    g.poser(1, { x: 0, y: 0 }, "note", false);
    vi.advanceTimersByTime(APPUI_LONG_MS);
    g.lever(1);
    expect(g.aBouge()).toBe(true);
    g.poser(1, { x: 0, y: 0 }, null, false);
    expect(g.aBouge()).toBe(false);
    g.poser(2, { x: 9, y: 0 }, null, false);
    g.lever(1);
    g.lever(2);
    expect(g.aBouge()).toBe(true);
    g.poser(1, { x: 0, y: 0 }, "note", false);
    g.bouger(1, { x: 50, y: 0 });
    g.lever(1);
    expect(g.aBouge()).toBe(true);
    g.poser(1, { x: 0, y: 0 }, "note", false);
    expect(g.aBouge()).toBe(false);
  });

  it("un doigt inconnu est ignoré", () => {
    const g = gestes();
    g.bouger(7, { x: 1, y: 1 });
    g.lever(7);
    expect(cam).toEqual({ x: 0, y: 0, z: 1 });
    // Il ne compte pas pour un second doigt.
    g.poser(1, { x: 0, y: 0 }, null, false);
    g.bouger(1, { x: 30, y: 0 });
    expect(cam).toEqual({ x: 30, y: 0, z: 1 });
  });

  it("un doigt levé sur trois : les deux autres continuent de pincer, sans saut", () => {
    const g = gestes();
    g.poser(1, { x: 0, y: 500 }, null, false);
    g.poser(2, { x: 100, y: 100 }, null, false);
    g.poser(3, { x: 200, y: 100 }, null, false);
    g.lever(1);
    expect(cam).toEqual({ x: 0, y: 0, z: 1 });
    g.bouger(3, { x: 300, y: 100 });
    expect(cam.z).toBe(2);
  });
});
