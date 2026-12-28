import { describe, expect, it } from "vitest";

import { type EtatTests, type Variante, type VersionMontree, aChoisir, avant, boutonTests, cheminDe, type Detection, aEprouver, direAvis, direDetection, direReculs, direTests, motTests, prete, reculsAVoir, versionsDe } from "./montrees";

const version = (id: string, v: Partial<VersionMontree> = {}): VersionMontree => ({
  id,
  quand: "2026-12-26T00:00:00Z",
  recette: "montrer",
  agent: "a1",
  nom: "Assistant",
  question: "",
  avis: null,
  tests: { etat: "en-cours", commande: "cargo test", duree: null, resume: "", raison: "", instables: false },
  image: true,
  variantes: [],
  reculs: [],
  reculsVus: false,
  creux: [],
  nombre: 0,
  detection: null,
  ...v,
});
const avis = (choix: "bon" | "changer" | "annuler") => ({ choix, texte: "", quand: "" });
const tests = (etat: EtatTests, t: Partial<VersionMontree["tests"]> = {}) => ({
  tests: { etat, commande: "x", duree: null, resume: "", raison: "", instables: false, ...t },
});

describe("les versions montrées", () => {
  it("se rangent par application", () => {
    const l = [version("3"), version("2", { recette: "site" }), version("1")];
    expect(versionsDe(l, "montrer").map((v) => v.id)).toEqual(["3", "1"]);
  });

  it("sont prêtes quand l'avis et les tests sont bons", () => {
    expect(prete(version("1", { avis: avis("bon"), ...tests("reussis") }))).toBe(true);
    expect(prete(version("1", { avis: avis("bon"), ...tests("en-cours") }))).toBe(false);
    expect(prete(version("1", { avis: avis("changer"), ...tests("reussis") }))).toBe(false);
    expect(prete(version("1", tests("reussis")))).toBe(false);
  });

  it("ne sont prêtes qu'une fois acceptés les tests retirés", () => {
    const reculs = [{ fichier: "a.py", tests: ["t"], ecartes: ["e"], verifications: ["v", "w"] }];
    const v = version("1", { avis: avis("bon"), ...tests("reussis"), reculs });
    expect([prete(v), prete({ ...v, reculsVus: true })]).toEqual([false, true]);
    expect([v, { ...v, reculsVus: true }, version("1")].map(reculsAVoir)).toEqual([true, false, false]);
    expect(direReculs(v).map((r) => `${r.fichier} ${r.quoi} ${r.ligne}`)).toEqual([
      "a.py Test retiré t",
      "a.py Test mis de côté e",
      "a.py Vérification retirée ou changée v",
      "a.py Vérification retirée ou changée w",
    ]);
  });

  it("se mettent à l'épreuve", () => {
    const d = (x: Partial<Detection>): Detection => ({ etat: "finie", prevus: 3, essayes: 3, survivants: [], raison: "", ...x });
    const defaut = { fichier: "a.py", ligne: 1, avant: "a", apres: "b" };
    expect(
      [
        d({ etat: "en-cours", prevus: 0, essayes: 0 }),
        d({ etat: "en-cours", essayes: 1 }),
        d({ etat: "en-cours", prevus: 1, essayes: 0 }),
        d({ etat: "coupee" }),
        d({ etat: "absente", raison: "pas de Git." }),
        d({}),
        d({ essayes: 1 }),
        d({ survivants: [defaut] }),
        d({ survivants: [defaut, defaut] }),
      ].map(direDetection),
    ).toEqual([
      "Les tests vont être mis à l'épreuve…",
      "Les tests sont mis à l'épreuve : 1 sur 3 petits défauts.",
      "Les tests sont mis à l'épreuve : 0 sur 1 petit défaut.",
      "La mise à l'épreuve des tests est arrêtée.",
      "Tests pas mis à l'épreuve : pas de Git.",
      "Les tests attrapent les 3 petits défauts glissés dans les lignes changées.",
      "Les tests attrapent le petit défaut glissé dans les lignes changées.",
      "Les tests laissent passer 1 petit défaut sur 3.",
      "Les tests laissent passer 2 petits défauts sur 3.",
    ]);
    const v = version("1", tests("reussis"));
    expect(
      [
        v,
        version("1", tests("echoues")),
        ...(["en-cours", "finie", "coupee", "absente"] as const).map((etat) => ({ ...v, detection: d({ etat }) })),
      ].map(aEprouver),
    ).toEqual([true, false, false, false, true, true]);
  });

  it("disent où en sont leurs tests", () => {
    const dit = (etat: EtatTests, t = {}, v = {}) => direTests(version("1", { ...tests(etat, t), ...v }));
    expect(dit("apres-avis")).toBe("Les tests complets partiront quand tu l'auras trouvée bonne.");
    expect(dit("accord")).toBe("Les tests complets attendent ton accord : ils tournent sur ton PC.");
    expect(dit("en-cours")).toBe("Les tests complets tournent sur une copie du code. Donne ton avis sans les attendre.");
    expect(dit("reussis", { duree: 12 })).toBe("Les tests complets ont réussi en 12 s.");
    expect(dit("reussis", { duree: 12 }, { avis: avis("bon") })).toBe(
      "Prête à commiter : tu l'as trouvée bonne, ses tests ont réussi en 12 s.",
    );
    expect(dit("reussis", { duree: 1 })).toBe("Les tests complets ont réussi en 1 s.");
    // Finis en moins d'une seconde : « en 0 s » ne dit rien.
    expect(dit("reussis", { duree: 0.9 })).toBe("Les tests complets ont réussi.");
    expect(dit("echoues")).toBe("Les tests complets ont échoué. Assistant est prévenu.");
    expect(dit("echoues", { duree: 12 })).toBe("Les tests complets ont échoué en 12 s. Assistant est prévenu.");
    expect(dit("reussis", {}, { avis: avis("bon") })).toBe("Prête à commiter : tu l'as trouvée bonne, ses tests ont réussi.");
    expect(dit("coupes", { raison: "Tu as rejeté cette version." })).toBe("Tests arrêtés. Tu as rejeté cette version.");
    expect(dit("absents", { raison: "pas de recette." })).toBe("Pas de tests complets : pas de recette.");
    expect(dit("absents")).toBeNull();
  });

  it("se résument en quelques mots dans la liste", () => {
    expect([null, avis("bon"), avis("changer"), avis("annuler")].map((a) => direAvis(version("1", { avis: a })))).toEqual([
      "Sans avis",
      "Bonne",
      "À changer",
      "Annulée",
    ]);
    const etats: EtatTests[] = ["apres-avis", "accord", "en-cours", "reussis", "echoues", "coupes", "absents"];
    expect(etats.map((e) => motTests(version("1", tests(e))))).toEqual([
      null,
      null,
      "tests en cours",
      "tests réussis",
      "tests échoués",
      "tests arrêtés",
      null,
    ]);
  });

  it("proposent de lancer leurs tests quand c'est utile", () => {
    const etats: EtatTests[] = ["apres-avis", "accord", "en-cours", "reussis", "echoues", "coupes", "absents"];
    const boutons = (v = {}) => etats.map((e) => boutonTests(version("1", { ...tests(e), ...v })));
    const attendus = ["Lancer les tests", "Lancer les tests", null, null, "Relancer les tests", "Relancer les tests", null];
    expect(boutons()).toEqual(attendus);
    expect(boutons({ avis: avis("bon") })).toEqual(attendus);
    expect(boutons({ avis: avis("changer") })).toEqual(etats.map(() => null));
    // Le projet n'en avait pas : il en a peut-être depuis.
    expect(boutonTests(version("1", tests("absents", { raison: "pas de recette." })))).toBe("Lancer les tests");
  });

  it("peuvent proposer des variantes, dont l'humain garde une", () => {
    const x = (id: string, choisie = false): Variante => ({ id, nom: id.toUpperCase(), chemin: `/${id}`, image: true, choisie });
    const deux = version("1", { variantes: [x("a"), x("b")] });
    expect([undefined, version("1"), deux, { ...deux, avis: avis("changer") }].map(aChoisir)).toEqual([false, false, true, false]);
    expect(cheminDe(undefined, null)).toBe("/");
    expect(cheminDe(version("1"), "a")).toBe("/");
    expect(cheminDe(deux, null)).toBe("/a");
    expect(cheminDe(deux, "b")).toBe("/b");
    const gardee = version("1", { avis: avis("bon"), variantes: [x("a"), x("b", true)] });
    expect(cheminDe(gardee, null)).toBe("/b");
    expect(cheminDe(gardee, "a")).toBe("/a");
    expect(direAvis(gardee)).toBe("Gardée : B");
    expect(direAvis({ ...deux, avis: avis("changer") })).toBe("À changer");
  });

  it("se comparent à la dernière bonne, sinon à celle d'avant", () => {
    const [d, c, b, a] = [version("d"), version("c"), version("b", { avis: avis("bon") }), version("a", { avis: avis("bon") })];
    const l = [d, c, b, a];
    expect(avant(l, d)?.id).toBe("b");
    expect(avant(l, b)?.id).toBe("a");
    expect(avant(l, a)).toBeNull();
    expect(avant([d, { ...c, image: false }, { ...b, image: false }, { ...a, avis: null }], d)?.id).toBe("a");
    expect(avant([d, c, { ...a, avis: null }], d)?.id).toBe("c");
  });
});
