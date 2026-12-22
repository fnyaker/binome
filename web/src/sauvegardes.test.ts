// La rubrique « Sauvegardes » des réglages (docs/sauvegardes.md) : les textes
// et les saisies.

import { describe, expect, it } from "vitest";

import type { Sauvegarde, Settings } from "./api";
import { avecGarde, avecExclus, avecIntervalle, avecDossier, decrire, raisonEnMots } from "./sauvegardes";

const reglages = { backupEvery: 24, backupDays: 7, backupWeeks: 4, backupDir: null, backupExclude: ["target"] } as unknown as Settings;

const s = (o: Partial<Sauvegarde>): Sauvegarde => ({
  nom: "n", projet: "P", at: "", raison: "manuelle", format: 2, fichiers: 12, octets: 2_500_000, avecFichiers: true, ...o,
});

describe("une sauvegarde en mots", () => {
  it("dit pourquoi elle a été faite", () => {
    expect((["automatique", "manuelle", "conversion", "avant-restauration"] as const).map(raisonEnMots)).toEqual([
      "automatique",
      "à la demande",
      "avant un changement de format",
      "avant une restauration",
    ]);
  });

  it("dit ce qu'elle contient et ce qui manque", () => {
    expect(decrire(s({}))).toBe("à la demande, 12 fichiers, 2,5 Mo ajoutés");
    expect(decrire(s({ fichiers: 1, octets: 0 }))).toBe("à la demande, 1 fichier, rien de nouveau");
    expect(decrire(s({ octets: 99_999 }))).toContain("moins de 0,1 Mo ajouté");
    expect(decrire(s({ octets: 100_000 }))).toContain(" 0,1 Mo ajoutés");
    expect(decrire(s({ avecFichiers: false }))).toBe("à la demande, 12 fichiers, 2,5 Mo ajoutés, sans les fichiers du projet");
    expect(decrire(s({ illisibles: ["a", "b"] }))).toBe("à la demande, 12 fichiers, 2,5 Mo ajoutés, illisibles : a, b");
    expect(decrire(s({ illisibles: [] }))).toBe("à la demande, 12 fichiers, 2,5 Mo ajoutés");
  });
});

describe("les saisies", () => {
  it("borne l'intervalle, en heures entières", () => {
    expect(avecIntervalle(reglages, 6.7)).toEqual({ ...reglages, backupEvery: 6 });
    expect(avecIntervalle(reglages, -1).backupEvery).toBe(0);
    expect(avecIntervalle(reglages, 9000).backupEvery).toBe(8760);
    expect(avecIntervalle(reglages, Number.NaN)).toBe(reglages);
  });

  it("borne ce qui est gardé", () => {
    expect(avecGarde(reglages, "backupDays", 3.2)).toEqual({ ...reglages, backupDays: 3 });
    expect(avecGarde(reglages, "backupDays", 0).backupDays).toBe(1);
    expect(avecGarde(reglages, "backupDays", 9999).backupDays).toBe(3650);
    expect(avecGarde(reglages, "backupWeeks", -3).backupWeeks).toBe(0);
    expect(avecGarde(reglages, "backupWeeks", 9999).backupWeeks).toBe(520);
    expect(avecGarde(reglages, "backupWeeks", Number.NaN)).toBe(reglages);
  });

  it("lit la liste des noms exclus et le dossier", () => {
    expect(avecExclus(reglages, " target, node_modules ,,").backupExclude).toEqual(["target", "node_modules"]);
    expect(avecExclus(reglages, "").backupExclude).toEqual([]);
    expect(avecDossier(reglages, " /mnt/disque ").backupDir).toBe("/mnt/disque");
    expect(avecDossier(reglages, "  ").backupDir).toBeNull();
  });
});
