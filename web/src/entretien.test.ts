// L'entretien (docs/entretien.md), côté interface : les phrases.

import { describe, expect, it } from "vitest";

import type { LignePlace, MisesAJour, PaquetHarness, Place, VersionsHarness } from "./api";
import { detail, etatBinome, etatHarness, poids, resumePlace, rendu, versDerniere, versOrigine } from "./entretien";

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

describe("les mises à jour", () => {
  const paquet = (o: Partial<PaquetHarness>): PaquetHarness => ({ nom: "p", version: "1.0.0", origine: "1.0.0", derniere: "1.0.0", nouvelle: false, ...o });
  const harness = (o: Partial<VersionsHarness>): VersionsHarness => ({ id: "h", nom: "H", paquets: [paquet({})], surCePc: null, pcAncien: false, ...o });
  const binome = (o: object) => ({ version: "0.1.0", commit: "abc", date: "", marche: [], ...o }) as unknown as MisesAJour["binome"];

  it("dit où en est Binome", () => {
    expect(etatBinome(binome({ etat: "a-jour" }))).toEqual({ classe: "ready", nom: "À jour", detail: "Version 0.1.0, abc." });
    expect(etatBinome(binome({ etat: "nouvelle", texte: "La version 2 est publiée." }))).toEqual({
      classe: "connecting",
      nom: "Plus récent",
      detail: "Version 0.1.0, abc. La version 2 est publiée.",
    });
    expect(etatBinome(binome({ etat: "inconnu", pourquoi: "Pas encore vérifié.", commit: "" }))).toEqual({
      classe: "",
      nom: "Inconnu",
      detail: "Version 0.1.0. Pas encore vérifié.",
    });
  });

  it("dit où en est un harness", () => {
    expect(etatHarness(harness({}))).toMatchObject({ nom: "À jour" });
    expect(etatHarness(harness({ paquets: [] }))).toMatchObject({ nom: "Non vérifié", classe: "" });
    expect(etatHarness(harness({ paquets: [paquet({}), paquet({ derniere: null })] }))).toMatchObject({ nom: "Inconnu", classe: "" });
    expect(etatHarness(harness({ paquets: [paquet({ derniere: null }), paquet({ nouvelle: true })] }))).toMatchObject({ nom: "Plus récent", classe: "connecting" });
  });

  it("passe aux dernières versions, ou revient à celles d'origine", () => {
    const h = harness({ paquets: [paquet({ nom: "a", nouvelle: true, derniere: "2.0.0" }), paquet({ nom: "b" })] });
    expect(versDerniere(h)).toEqual({ a: "2.0.0" });
    expect(versOrigine(h)).toEqual({});
    expect(versDerniere(harness({ paquets: [paquet({ derniere: null, nouvelle: true })] }))).toEqual({});
    expect(versOrigine(harness({ paquets: [paquet({ nom: "a", version: "2.0.0" })] }))).toEqual({ a: "1.0.0" });
  });
});
