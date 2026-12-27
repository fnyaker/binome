// L'entretien (docs/entretien.md), côté interface : les phrases.

import { describe, expect, it } from "vitest";

import type { LignePlace, Place } from "./api";
import { detail, poids, resumePlace, rendu } from "./entretien";

const place = (o: Partial<Place>): Place => ({ libre: 40e9, taille: 500e9, postes: [], ...o });
const poste = (octets: number) => ({ cle: "images" as const, nom: "", aide: "", octets, lignes: [] });
const ligne = (o: Partial<LignePlace>): LignePlace => ({ cle: "images:x", nom: "", octets: 2e6, rendus: 2e6, perte: "", ...o });

describe("la place sur le disque", () => {
  it("dit ce que Binome prend et ce qui reste", () => {
    expect(resumePlace(place({ postes: [poste(1.5e9), poste(5e8)] }))).toBe("Binome garde 2,0 Go. Il reste 40,0 Go sur 500,0 Go.");
    expect(resumePlace(place({ libre: null }))).toBe("Binome ne garde rien.");
    expect(resumePlace(place({ taille: null, postes: [poste(50_000)] }))).toBe("Binome garde moins de 0,1 Mo.");
  });

  it("dit un poids en mots", () => {
    expect([0, 1, 99_999, 100_000, 12e6].map(poids)).toEqual(["rien", "moins de 0,1 Mo", "moins de 0,1 Mo", "0,1 Mo", "12 Mo"]);
  });

  it("dit ce que le nettoyage rend, s'il en rend moins que la ligne", () => {
    expect(rendu(ligne({}))).toBe("rend 2,0 Mo");
    expect(rendu(ligne({ rendus: 0 }))).toBe("ne rend presque rien");
    expect(rendu(ligne({ rendus: 99_999 }))).toBe("ne rend presque rien");
    expect(rendu(ligne({ rendus: 100_000 }))).toBe("rend 0,1 Mo");
  });

  it("met la date d'un projet jeté en français", () => {
    expect(detail(ligne({ detail: "binome-codex:0" }))).toBe("binome-codex:0");
    expect(detail(ligne({}))).toBe("");
    expect(detail(ligne({ cle: "corbeille:p", detail: "2026-03-05T10:00:00Z" }))).toMatch(/^jeté le 5 mars 2026, \d\d:00$/);
    expect(detail(ligne({ cle: "corbeille:p", detail: "" }))).toBe("");
  });
});
