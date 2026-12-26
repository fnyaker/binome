import { expect, it } from "vitest";

import { lieuDe } from "./lieux";
import type { ElementJSON } from "./schema";

const el = (canvas: string, p: Partial<ElementJSON> = {}): ElementJSON => ({ canvas, kind: "note", x: 0, y: 0, w: 1, h: 1, text: "", ...p });
const p = {
  canvases: {
    root: { name: "", parent: null },
    a: { name: "", parent: "root" },
    b: { name: "", parent: "a" },
    seul: { name: "", parent: "root" },
  },
  elements: {
    n: el("root"),
    cache: el("root", { cadre: "f" }),
    f: el("root", { kind: "cadre", plie: true }),
    pa: el("root", { kind: "portal", target: "a" }),
    faux: el("a", { kind: "portal", target: "a" }),
    pb: el("a", { kind: "portal", target: "b", cadre: "g" }),
    g: el("a", { kind: "cadre", plie: true }),
    fond: el("b"),
    s: el("seul"),
  },
};
const la = (element: string, canevas: string, ouvert: string) => lieuDe(p, { element, canevas }, ouvert);

it("un agent se voit sur la carte qu'il écrit, ou sur le cadre plié qui la cache", () => {
  expect(la("n", "root", "root")).toBe("n");
  expect(la("cache", "root", "root")).toBe("f");
  // Effacée depuis : il n'est plus nulle part.
  expect(la("partie", "root", "root")).toBeNull();
});

it("dans un sous-canevas, il se voit sur le portail qui y mène, à toute profondeur", () => {
  expect(la("fond", "b", "root")).toBe("pa");
  expect(la("fond", "b", "a")).toBe("g");
  expect(la("fond", "b", "b")).toBe("fond");
  // Même quand ce qu'il a écrit n'est plus là, ou a changé de canevas.
  expect(la("partie", "b", "root")).toBe("pa");
  expect(la("fond", "root", "root")).toBe("pa");
});

it("ailleurs, ou sans portail, il ne se voit pas", () => {
  expect(la("n", "root", "a")).toBeNull();
  expect(la("s", "seul", "root")).toBeNull();
  expect(la("fond", "b", "seul")).toBeNull();
});
