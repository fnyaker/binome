import { describe, expect, it, vi } from "vitest";

import { defilerVers } from "./defiler";

/** Une vue de 100 sur 100, montrée à l'échelle `k`, et un élément dedans. */
function monter(k: number, x: number, y: number, w: number, h: number) {
  const [scene, el] = [document.createElement("div"), document.createElement("p")];
  const rect = (a: number, b: number, c: number, d: number) => () => new DOMRect(50 + a * k, 50 + b * k, c * k, d * k);
  scene.getBoundingClientRect = rect(0, 0, 100, 100);
  Object.defineProperty(scene, "offsetWidth", { value: 100 });
  el.getBoundingClientRect = rect(x, y, w, h);
  scene.scrollBy = vi.fn() as never;
  return { scene, el, fait: () => vi.mocked(scene.scrollBy).mock.calls[0] };
}

describe("montrer un élément sans bouger le canevas", () => {
  it.each<[string, [number, number, number, number], [number, number]]>([
    ["déjà là", [10, 10, 20, 20], [0, 0]],
    ["juste au bord", [0, 80, 100, 20], [0, 0]],
    ["au-dessus", [10, -30, 20, 20], [0, -30]],
    ["en dessous", [10, 90, 20, 20], [0, 10]],
    ["à droite", [95, 0, 20, 20], [15, 0]],
    ["plus large que la vue : son début", [40, 0, 300, 20], [40, 0]],
    ["plus grand que la vue : son début", [0, 40, 20, 300], [0, 40]],
  ])("%s", (_, place, attendu) => {
    for (const k of [1, 0.5]) {
      const m = monter(k, ...place);
      defilerVers(m.scene, m.el, "proche");
      expect(m.fait().map((v) => Number(v) + 0)).toEqual(attendu);
    }
  });

  it("au début, ou au milieu", () => {
    const m = monter(2, 0, 10, 20, 20);
    defilerVers(m.scene, m.el, "debut");
    expect(m.fait()).toEqual([0, 10]);
    const n = monter(2, 0, 200, 20, 20);
    defilerVers(n.scene, n.el, "milieu");
    expect(n.fait()).toEqual([0, 160]);
  });

  it("une vue cachée ne bouge pas de travers", () => {
    const m = monter(0, 0, 10, 20, 20);
    defilerVers(m.scene, m.el, "debut");
    expect(m.fait()).toEqual([0, 0]);
  });
});
