import { afterEach, describe, expect, it, vi } from "vitest";

import { pageVisible, titreOnglet } from "./onglet";

afterEach(() => vi.restoreAllMocks());

describe("l'onglet du navigateur", () => {
  it("porte le nom du projet et ce qui attend", () => {
    expect(titreOnglet("Robot", 0)).toBe("Robot · Binome");
    expect(titreOnglet("Robot", 2)).toBe("(2) Robot · Binome");
    expect(titreOnglet(" Robot ", 0)).toBe("Robot · Binome");
    expect(titreOnglet("  ", 0)).toBe("Binome");
    expect(titreOnglet("", 1)).toBe("(1) Binome");
  });

  it("sait s'il est regardé", () => {
    expect(pageVisible()).toBe(true);
    const etat = vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    document.dispatchEvent(new Event("visibilitychange"));
    expect(pageVisible()).toBe(false);
    etat.mockReturnValue("visible");
    document.dispatchEvent(new Event("visibilitychange"));
    expect(pageVisible()).toBe(true);
  });
});
