// Les bibliothèques des cartes suivent la langue de la page (docs/langues.md § 5).

import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { Mesh } from "three";

import { lireDuDepot } from "../../essais/depot";
import { texte as pont } from "../cartes/textes-pont";
import { dansCombien, verdict } from "./apprendre";
import * as D from "./donnees";
import { lireDxf } from "./plan/dxf";
import { lireKicad, nomenclature } from "./plan/kicad";
import { lire } from "./trois/lire";
import { arbre } from "./trois/pieces";

beforeEach(() => (document.documentElement.lang = "en"));
afterEach(() => (document.documentElement.lang = ""));

describe("les bibliothèques en anglais", () => {
  it("disent les jours et la confiance", () => {
    expect(["2026-01-05", "2026-01-06", "2026-01-08"].map((j) => dansCombien(j, "2026-01-05"))).toEqual(["today", "tomorrow", "in 3 days"]);
    expect(verdict([{ sur: 90, juste: 1 }])).toBe("4 more judged predictions, and you will see whether your confidence is well placed.");
    expect(verdict(Array(5).fill({ sur: 90, juste: 0 }))).toBe("Overconfident: you say 90% on average, you are right 0% of the time.");
  });

  it("écrivent les nombres, les dates et les colonnes à la façon de la région", () => {
    expect([1234.5, 1e-9].map(D.ecrireNombre)).toEqual(["1,234.5", "1.000e-9"]);
    expect(D.dateCourte(new Date(2026, 0, 5).getTime(), 9 * 86_400_000)).toBe("Jan 5");
    expect(D.ecrire(new Date(2026, 0, 5, 14).getTime(), "date")).toBe("1/5/2026, 2:00:00 PM");
    expect(D.deTexte("1,2").colonnes.map((c) => c.nom)).toEqual(["Column 1", "Column 2"]);
    expect(D.tableDeFlux().colonnes[0].nom).toBe("Time");
    expect(() => D.deTexte("")).toThrow("There is no data yet.");
  });

  it("nomment les couches et la nomenclature d'un plan", () => {
    const schema = `(kicad_sch (wire (pts (xy 0 0) (xy 1 0))))`;
    expect(lireKicad(schema).scene.couches.map((c) => c.nom)).toEqual(["Wires"]);
    const zone = `(kicad_pcb (layers (0 "F.Cu" signal)) (zone (filled_polygon (layer "F.Cu") (pts (xy 0 0) (xy 1 0) (xy 1 1)))))`;
    expect(lireKicad(zone).scene.couches.map((c) => c.nom)).toEqual(["F.Cu, planes"]);
    expect(nomenclature([{ ref: "R1", valeur: "10k", empreinte: "0603" }])).toEqual({
      colonnes: ["References", "Quantity", "Value", "Footprint"],
      lignes: [{ References: "R1", Quantity: 1, Value: "10k", Footprint: "0603" }],
    });
    expect(() => lireDxf("x\n1")).toThrow("Unreadable DXF at line 1: a group code is expected.");
  });

  it("disent ce qui ne se montre pas en 3D", async () => {
    await expect(lire("a.txt", new ArrayBuffer(0), () => Promise.reject(new Error()))).rejects.toThrow("This kind of file cannot be shown here: .step");
    expect(arbre(new Mesh()).map((n) => n.nom)).toEqual(["Part 1"]);
  });
});

it("le pont reconnaît le débit dépassé dans la langue du moteur", () => {
  const moteur = JSON.parse(lireDuDepot("crates/binome-langue/langues/en.json").toString()) as Record<string, string>;
  expect(moteur["Trop d'événements : {max} par seconde au plus."].startsWith(pont("Trop d'événements"))).toBe(true);
  expect(pont("Trop d'événements")).not.toContain("Trop");
});
