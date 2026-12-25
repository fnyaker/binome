import { describe, expect, it } from "vitest";

import { dateHeure } from "./dates";

describe("dates en français", () => {
  const le = new Date(2026, 11, 5, 9, 4, 7);
  it("écrit le jour, le mois en lettres et l'heure sur 24 h", () => {
    expect(dateHeure(le)).toBe("5 déc. 2026, 09:04");
    expect(dateHeure(le.toISOString())).toBe("5 déc. 2026, 09:04");
  });
  it("ajoute les secondes à la demande", () => {
    expect(dateHeure(le, true)).toBe("5 déc. 2026, 09:04:07");
  });
});
