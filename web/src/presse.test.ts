import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Copie } from "./schema";

const note = (text: string): Copie => ({ element: { canvas: "root", kind: "note", x: 0, y: 0, w: 1, h: 1, text } });

/** Un presse-papiers. */
function transfert() {
  const d = new Map<string, string>();
  return { d, setData: (t: string, v: string) => void d.set(t, v), getData: (t: string) => d.get(t) ?? "" };
}
/** Un onglet neuf : le module repart de rien, le stockage reste. */
async function onglet() {
  vi.resetModules();
  return import("./presse");
}

beforeEach(() => localStorage.clear());
afterEach(() => vi.restoreAllMocks());

describe("le presse-papiers du canevas", () => {
  it("rend les éléments copiés, dans cet onglet et dans un autre", async () => {
    const t = transfert();
    const a = await onglet();
    expect(a.derniers()).toEqual([]);
    a.mettre(t, [note("un"), note("deux")]);
    expect(t.getData("text/plain")).toBe("un\n\ndeux");
    // Les noms que lisent les autres onglets, d'une version à l'autre.
    expect([...t.d.keys()]).toEqual(["application/x-binome", "text/plain"]);
    expect(localStorage.getItem("binome.presse")).toContain(t.getData("application/x-binome"));
    expect(a.prendre(t)).toEqual({ copies: [note("un"), note("deux")] });
    const b = await onglet();
    expect(b.prendre(t)).toEqual({ copies: [note("un"), note("deux")] });
    expect(b.derniers()).toHaveLength(2);
    // Copié ailleurs depuis : c'est le dernier qui compte.
    const u = transfert();
    b.mettre(u, [note("trois")]);
    expect(a.derniers()).toEqual([note("trois")]);
    expect(a.prendre(u)).toEqual({ copies: [note("trois")] });
    expect(a.prendre(t)).toEqual({ texte: "un\n\ndeux" });
  });

  it("d'une page étrangère, ne prend que le texte", async () => {
    const { prendre } = await onglet();
    const t = transfert();
    expect(prendre(t)).toBeNull();
    t.setData("text/plain", "  \n");
    expect(prendre(t)).toBeNull();
    t.setData("text/plain", " une idée ");
    expect(prendre(t)).toEqual({ texte: "une idée" });
    t.setData("application/x-binome", "devinée");
    expect(prendre(t)).toEqual({ texte: "une idée" });
  });

  it("se colle encore ici quand le stockage refuse ou s'abîme", async () => {
    const { mettre, prendre } = await onglet();
    const avant = transfert();
    mettre(avant, [note("avant")]);
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("plein");
    });
    const t = transfert();
    mettre(t, [note("gros")]);
    expect(prendre(t)).toEqual({ copies: [note("gros")] });
    vi.restoreAllMocks();
    localStorage.setItem("binome.presse", "{");
    expect(prendre(t)).toEqual({ copies: [note("gros")] });
  });
});
