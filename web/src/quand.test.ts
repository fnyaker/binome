import { describe, expect, it } from "vitest";

import { ilYA, jourChange, nomJour, regrouper } from "./quand";

describe("ilYA", () => {
  const maintenant = new Date(2026, 11, 25, 12, 0, 0).getTime();
  const avant = (ms: number) => ilYA(new Date(maintenant - ms).toISOString(), maintenant);
  const [min, h] = [60_000, 3_600_000];

  it("dit le temps passé, du plus fin au plus large", () => {
    expect(avant(-5000)).toBe("à l'instant");
    expect(avant(59_999)).toBe("à l'instant");
    expect(avant(min)).toBe("il y a 1 min");
    expect(avant(59 * min + 59_999)).toBe("il y a 59 min");
    expect(avant(h)).toBe("il y a 1 h");
    expect(avant(12 * h)).toBe("il y a 12 h");
  });

  it("hier se compte en jours du calendrier, puis vient la date", () => {
    expect(avant(12 * h + 1)).toBe("hier");
    expect(avant(36 * h)).toBe("hier");
    expect(avant(36 * h + 1)).toBe("le 23 décembre");
    expect(ilYA(new Date(2025, 11, 31, 9).toISOString(), maintenant)).toBe("le 31 décembre 2025");
  });
});

describe("regrouper", () => {
  const e = (actorId: string, summary: string, at: string) => ({ actorId, summary, at });

  it("réunit les entrées qui se suivent, du même acteur et de même résumé", () => {
    const [a, b, c, d, f] = [e("h", "édition", "5"), e("h", "édition", "4"), e("x", "édition", "3"), e("x", "note", "2"), e("h", "édition", "1")];
    expect(regrouper([a, b, c, d, f])).toEqual([
      { ...a, fois: 2 },
      { ...c, fois: 1 },
      { ...d, fois: 1 },
      { ...f, fois: 1 },
    ]);
    expect(regrouper([])).toEqual([]);
  });
});

describe("les jours", () => {
  const maintenant = new Date(2026, 0, 2, 9).getTime();
  const [soir, matin] = [new Date(2026, 0, 1, 23, 59).toISOString(), new Date(2026, 0, 2, 0, 1).toISOString()];

  it("se nomment comme on les dit", () => {
    expect(nomJour(new Date(matin), maintenant)).toBe("Aujourd'hui");
    expect(nomJour(new Date(soir), maintenant)).toBe("Hier");
    expect(nomJour(new Date(2026, 0, 3), maintenant)).toBe("3 janvier");
    expect(nomJour(new Date(2025, 11, 31, 23), maintenant)).toBe("31 décembre 2025");
  });

  it("se disent dans le fil quand ils changent, et en tête s'il commence un autre jour", () => {
    expect(jourChange(undefined, matin, maintenant)).toBeNull();
    expect(jourChange(undefined, soir, maintenant)).toBe("Hier");
    expect(jourChange(soir, soir, maintenant)).toBeNull();
    expect(jourChange(soir, matin, maintenant)).toBe("Aujourd'hui");
  });
});
