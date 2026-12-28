import { describe, expect, it } from "vitest";

import { choixDeMachine, montrerMachine } from "./choixMachine";

const machines = [
  { nom: "pc", allumee: false },
  { nom: "serveur", allumee: true },
];

describe("la machine où travaille un agent", () => {
  it("se choisit dès qu'il y en a deux, ou quand un choix reste à défaire", () => {
    expect(montrerMachine(machines, null)).toBe(true);
    expect(montrerMachine(machines.slice(1), null)).toBe(false);
    expect(montrerMachine(undefined, undefined)).toBe(false);
    expect(montrerMachine(undefined, "seulement:pc")).toBe(true);
  });

  it("chaque machine se préfère ou s'impose, et celle éteinte le dit", () => {
    expect(choixDeMachine(machines)).toEqual([
      { valeur: "", libelle: "Automatique" },
      { valeur: "prefere:pc", libelle: "De préférence sur « pc » (éteinte)" },
      { valeur: "seulement:pc", libelle: "Seulement sur « pc » (éteinte)" },
      { valeur: "prefere:serveur", libelle: "De préférence sur « serveur »" },
      { valeur: "seulement:serveur", libelle: "Seulement sur « serveur »" },
    ]);
    expect(choixDeMachine(undefined)).toHaveLength(1);
  });

  it("un agent suit son harness, ou s'en écarte, même pour « Automatique »", () => {
    const suivi = (m: string | null) => choixDeMachine(machines, { machine: m }).slice(0, 2);
    expect(suivi("seulement:pc")).toEqual([
      { valeur: "", libelle: "Comme son harness (Seulement sur « pc » (éteinte))" },
      { valeur: "auto", libelle: "Automatique" },
    ]);
    expect(suivi(null)[0].libelle).toBe("Comme son harness (Automatique)");
    expect(suivi("auto")[0].libelle).toBe("Comme son harness (Automatique)");
    expect(suivi("seulement:partie")[0].libelle).toBe("Comme son harness (seulement:partie)");
  });
});
