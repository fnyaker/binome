import { describe, expect, it } from "vitest";

import { lireBorne } from "./nombre";

describe("nombre saisi", () => {
  it("reste entre ses bornes et sur son pas", () => {
    expect(lireBorne("12", 0, 100)).toBe(12);
    expect(lireBorne("12.6", 0, 100)).toBe(13);
    expect(lireBorne("-4", 0, 100)).toBe(0);
    expect(lireBorne("400", 0, 100)).toBe(100);
    expect(lireBorne("0,34", 0, 10, 0.1)).toBe(0.3);
    expect(lireBorne("0.7", 0.3, 10, 0.1)).toBe(0.7);
  });
  it("illisible, ne change rien", () => {
    expect(lireBorne("", 0, 100)).toBeNull();
    expect(lireBorne("  ", 0, 100)).toBeNull();
    expect(lireBorne("dix", 0, 100)).toBeNull();
    expect(lireBorne("1e999", 0, 100)).toBeNull();
  });
});
