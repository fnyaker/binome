import { afterEach, describe, expect, it, vi } from "vitest";

import { type Machine, api } from "./api";
import { arrivee, details } from "./machines";

afterEach(() => vi.unstubAllGlobals());

const m = (id: string, reliee = true): Machine => ({
  id,
  nom: id,
  inscriteLe: "2026-12-28T10:00:00Z",
  vueLe: "2026-12-28T11:00:00Z",
  reliee,
  moyens: { coeurs: 8, memoireMo: 16_384 },
});

describe("les machines", () => {
  it("parlent à leurs routes", async () => {
    const appel = vi.fn(async (_u: string, _i: RequestInit) => Response.json({}));
    vi.stubGlobal("fetch", appel);
    await api.machines();
    await api.codeMachine();
    await api.retirerMachine("m1");
    expect(appel.mock.calls.map(([u, i]) => [i.method, u])).toEqual([
      [undefined, "/api/machines"],
      ["POST", "/api/machines/code"],
      ["DELETE", "/api/machines/m1"],
    ]);
  });

  it("disent ce qu'elles offrent, et quand elles étaient là", () => {
    const midi = Date.parse("2026-12-28T12:00:00Z");
    const dit = (coeurs: number, memoireMo: number, reliee = true) => details({ ...m("a", reliee), moyens: { coeurs, memoireMo } }, midi);
    expect(dit(8, 16_384)).toBe("8 cœurs, 16 Go de mémoire");
    expect(dit(1, 512)).toBe("1 cœur, 512 Mo de mémoire");
    expect(dit(2, 1024)).toBe("2 cœurs, 1 Go de mémoire");
    expect(dit(2, 31_900, false)).toBe("2 cœurs, 31 Go de mémoire, vu il y a 1 h");
    // Un PC qui n'a pas su les lire.
    expect(dit(4, 0)).toBe("4 cœurs");
    expect(dit(0, 0)).toBe("");
    expect(dit(0, 0, false)).toBe("vu il y a 1 h");
  });

  it("se reconnaissent à leur arrivée", () => {
    expect(arrivee([m("a")], [m("a"), m("b")])?.id).toBe("b");
    expect(arrivee([m("a")], [m("a")])).toBeNull();
    expect(arrivee([m("a"), m("b")], [m("a"), m("b")])).toBeNull();
    // Inscrite, mais déjà repartie.
    expect(arrivee([], [m("a", false)])).toBeNull();
    // Une ancienne qui revient n'est pas celle qu'on ajoute.
    expect(arrivee([m("a", false)], [m("a")])).toBeNull();
  });
});
