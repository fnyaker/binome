import { describe, expect, it } from "vitest";

import { consigneDeCarte } from "./messageCarte";

describe("consigne d'une carte à un agent", () => {
  it("se résume à sa première ligne, la suite à la demande", () => {
    expect(consigneDeCarte("[carte « File »] Cette tâche est pour toi : « Un » (t:1).\nLe détail.\nAppelle finir_tache\n")).toEqual({
      debut: "[carte « File »] Cette tâche est pour toi : « Un » (t:1).",
      suite: "Le détail.\nAppelle finir_tache",
    });
  });

  it("laisse entier ce qui tient en une ligne ou ne vient pas d'une carte", () => {
    for (const t of ["[carte « File »] Que faire ?", "Tournoi fini.\nCompare.", "Vu dans\n[carte « File »] ceci", "[carte « File »] Oui\n"])
      expect(consigneDeCarte(t)).toBeNull();
  });
});
