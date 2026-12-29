import { describe, expect, it } from "vitest";

import { extraire, fichierDe } from "./confiance";

const lu = (l: string) => extraire(l).badge;

describe("le badge de confiance", () => {
  it("se lit sur la dernière ligne, qui quitte le texte", () => {
    expect(
      extraire("Mets 10 kΩ.\n\nConfiance : moyenne. Incertain : la valeur de C3. Sources : docs/alim.md:12 ; mesure de ce matin.\n"),
    ).toEqual({
      texte: "Mets 10 kΩ.",
      badge: { niveau: "moyenne", incertain: "la valeur de C3", sources: ["docs/alim.md:12", "mesure de ce matin"] },
    });
  });

  it("se lit aussi en anglais, telle que la consigne anglaise la demande", () => {
    expect(
      extraire("Use 10 kΩ.\n\nConfidence: medium. Uncertain: the value of C3. Sources: docs/alim.md:12; this morning's measurement."),
    ).toEqual({
      texte: "Use 10 kΩ.",
      badge: { niveau: "moyenne", incertain: "the value of C3", sources: ["docs/alim.md:12", "this morning's measurement"] },
    });
    expect(lu("**confidence: High**. Uncertain: Nothing. Sources: none.")).toEqual({ niveau: "haute", incertain: "", sources: [] });
    expect(lu("Confidence: low. Source: a.rs:3")).toEqual({ niveau: "basse", incertain: "", sources: ["a.rs:3"] });
    for (const t of ["Confidence: total.", "Confidence: high, I think.", "Confidence: haute.", "Confiance : high."]) expect(lu(t)).toBeNull();
  });

  it("se passe de ce qui manque, et des mots « rien » et « aucune »", () => {
    expect(lu("Confiance : haute")).toEqual({ niveau: "haute", incertain: "", sources: [] });
    expect(lu("Confiance:haute")).toEqual({ niveau: "haute", incertain: "", sources: [] });
    expect(lu("**Confiance\u00a0: Basse.** Incertain : tout")).toEqual({ niveau: "basse", incertain: "tout", sources: [] });
    expect(lu("Confiance : haute. Incertain : Rien. Sources : aucune.")).toEqual({ niveau: "haute", incertain: "", sources: [] });
    expect(lu("Confiance : haute. Source : `a.rs:3`, vu ce matin")).toEqual({ niveau: "haute", incertain: "", sources: ["a.rs:3, vu ce matin"] });
    expect(lu("Confiance : haute. Sources : a ; ; b.c")).toMatchObject({ sources: ["a", "b.c"] });
    expect(lu("Confiance : haute. Incertain : rien . Sources : aucune .")).toEqual({ niveau: "haute", incertain: "", sources: [] });
    expect(lu("Confiance : haute. Incertain : la\u00a0valeur")).toMatchObject({ incertain: "la valeur" });
    expect(lu("*Confiance : haute. Sources : a_b.c*")).toMatchObject({ sources: ["a_b.c"] });
  });

  it("tolère les blancs en plus ou en moins, et les majuscules", () => {
    const attendu = { niveau: "haute", incertain: "x", sources: ["a"] };
    expect(lu("Confiance: haute.Incertain:x.Sources:a")).toEqual(attendu);
    expect(lu("  Confiance  : haute.  Incertain :  x .  Sources :  a  ")).toEqual(attendu);
    expect(lu("Confiance : haute. Incertain : AUCUN. Sources : Rien")).toEqual({ niveau: "haute", incertain: "", sources: [] });
    expect(extraire("Oui.\n  Confiance : haute.  ")).toMatchObject({ texte: "Oui.", badge: { niveau: "haute" } });
  });

  it("laisse le texte tel quel sans cette ligne exacte", () => {
    for (const t of [
      "Bonjour",
      "",
      "Confiance : totale.",
      "Ma Confiance : haute.",
      "Confiance : hautement probable",
      "Confiance : haute, je crois.",
      "Confiance : haute.\n\nEt la suite.",
    ])
      expect(extraire(t)).toEqual({ texte: t, badge: null });
  });

  it("reconnaît une source qui est un fichier, avec ses lignes", () => {
    expect(fichierDe("src/main.rs")).toEqual({ chemin: "src/main.rs" });
    expect(fichierDe("docs/alim.md:12")).toEqual({ chemin: "docs/alim.md", lignes: { de: 12, a: 12 } });
    expect(fichierDe("a.c:13-19")).toEqual({ chemin: "a.c", lignes: { de: 13, a: 19 } });
    expect(fichierDe("a.c:3-9")).toEqual({ chemin: "a.c", lignes: { de: 3, a: 9 } });
    for (const s of ["mesure de ce matin", "voir a.c", "https://exemple.fr/a.html", "Makefile", "a.c:", "/etc/a.conf", "../a.md", "3.14"])
      expect(fichierDe(s)).toBeNull();
  });
});
