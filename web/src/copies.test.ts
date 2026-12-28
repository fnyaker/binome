import { describe, expect, it } from "vitest";

import { type Copie, bilanMiseAJour, etatDe, nombreARelire, suiteMiseAJour } from "./copies";

const copie = (p: Partial<Copie> = {}): Copie => ({
  id: "a1",
  nom: "Ada",
  quand: "",
  fichiers: [{ chemin: "a", genre: "modifie", plus: 1, moins: 0, garde: true }],
  retard: 0,
  sceau: "s",
  vivant: true,
  occupe: false,
  ...p,
});

describe("où en est une copie", () => {
  it("dit d'abord ce qui empêche d'agir", () => {
    expect(etatDe(copie({ occupe: true, vivant: false }))).toBe("Au travail");
    expect(etatDe(copie({ vivant: false }))).toBe("Agent retiré");
    expect(etatDe(copie({ fichiers: [] }))).toBe("Rien de neuf");
    expect(etatDe(copie())).toBe("À relire");
  });

  it("compte celles à relire : arrêtées, avec du travail", () => {
    const l = [copie(), copie({ vivant: false }), copie({ occupe: true }), copie({ fichiers: [] })];
    expect(nombreARelire(l)).toBe(2);
    expect(nombreARelire([])).toBe(0);
  });
});

describe("ce qu'une mise à jour a fait", () => {
  const vide = { repris: [], conflits: [], gardes: [] };
  it("le dit en une phrase par cas", () => {
    expect(bilanMiseAJour("Ada", vide)).toBe("La copie d'Ada est déjà à jour.");
    expect(bilanMiseAJour("Ada", { ...vide, repris: ["a"] })).toBe("La copie d'Ada est à jour : 1 fichier repris du projet.");
    expect(bilanMiseAJour("Bob", vide)).toBe("La copie de Bob est déjà à jour.");
    expect(bilanMiseAJour("Bob", { ...vide, repris: ["a"] })).toBe("La copie de Bob est à jour : 1 fichier repris du projet.");
    expect(bilanMiseAJour("Bob", { ...vide, repris: ["a", "b"] })).toBe("La copie de Bob est à jour : 2 fichiers repris du projet.");
    expect(bilanMiseAJour("Ada", { repris: ["a", "b"], conflits: ["src/c"], gardes: ["d", "e"] })).toBe(
      "La copie d'Ada est à jour : 2 fichiers repris du projet. Conflits marqués dans src/c. Gardé de la copie, sans fusion possible : d, e.",
    );
    expect(bilanMiseAJour("Ada", { ...vide, conflits: ["c"] })).toBe("La copie d'Ada est à jour. Conflits marqués dans c.");
    expect(bilanMiseAJour("Bob", { ...vide, conflits: ["c", "e"], gardes: ["d", "f"] })).toBe(
      "La copie de Bob est à jour. Conflits marqués dans c, e. Gardé de la copie, sans fusion possible : d, f.",
    );
  });

  it("propose de confier les conflits à l'agent encore là", () => {
    const heurt = { ...vide, conflits: ["c", "d"] };
    expect(suiteMiseAJour(copie(), heurt)).toBe(
      "@Ada J'ai mis ta copie à jour avec le projet. Règle les conflits marqués dans : c, d.",
    );
    expect(suiteMiseAJour(copie({ vivant: false }), heurt)).toBeNull();
    expect(suiteMiseAJour(copie(), { ...vide, repris: ["a"], gardes: ["b"] })).toBeNull();
  });
});
