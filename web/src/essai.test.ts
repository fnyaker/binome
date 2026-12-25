import { describe, expect, it } from "vitest";

import { lireEssai } from "./essai";

describe("la page d'essai", () => {
  it("lit ce que le moteur demande", () => {
    expect(lireEssai("?essai=b1&projet=p1&cartes=c1,c2&theme=papier&pleine=1")).toEqual({
      billet: "b1",
      projet: "p1",
      cartes: ["c1", "c2"],
      theme: "papier",
      pleine: true,
    });
    expect(lireEssai("?essai=b1&pleine=0")).toEqual({ billet: "b1", projet: "", cartes: [], theme: null, pleine: false });
  });

  it("sans billet, c'est l'application", () => {
    expect(lireEssai("?projet=p1")).toBeNull();
    expect(lireEssai("?essai=")).toBeNull();
  });
});
