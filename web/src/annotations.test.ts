import { describe, expect, it } from "vitest";

import {
  type Annotation,
  annotationsDe,
  coupe,
  couper,
  etiquette,
  estAncienne,
  lieuDe,
  lignesDuDocument,
  lireEtiquette,
  texteDansZone,
  versAgent,
  versEndroit,
  zoneDe,
} from "./annotations";

const une = (plus: Partial<Annotation> = {}): Annotation => ({
  chemin: "a.pdf",
  auteur: "Moi",
  quand: "2026-12-25T10:00:00Z",
  texte: "à revoir",
  ou: { page: 1 },
  extrait: "",
  etat: "ouverte",
  reponses: [],
  ...plus,
});

describe("les annotations d'une carte", () => {
  it("ne sont que celles du fichier montré, dans l'ordre du fichier, les résolues à la fin", () => {
    const etat = {
      "annotation:a": une({ ou: { page: 2 } }),
      "annotation:b": une({ ou: { page: 1, zone: [0, 0.8, 0.1, 0.1] } }),
      "annotation:c": une({ ou: { page: 1, zone: [0, 0.2, 0.1, 0.1] } }),
      "annotation:d": une({ ou: { page: 1 }, etat: "resolue" }),
      "annotation:e": une({ chemin: "b.pdf" }),
      "annotation:f": { chemin: "a.pdf" },
      "annotation:g": null,
      autre: une(),
    };
    expect(annotationsDe(etat, "a.pdf").map((a) => a.id)).toEqual(["c", "b", "a", "d"]);
    expect(annotationsDe(undefined, "a.pdf")).toEqual([]);
  });
  it("au même endroit, la plus ancienne d'abord ; par ligne et par instant aussi", () => {
    const etat = {
      "annotation:a": une({ ou: { lignes: [9, 9] } }),
      "annotation:b": une({ ou: { lignes: [2, 4] }, quand: "2026-12-25T12:00:00Z" }),
      "annotation:c": une({ ou: { lignes: [2, 3] }, quand: "2026-12-25T11:00:00Z" }),
    };
    expect(annotationsDe(etat, "a.pdf").map((a) => a.id)).toEqual(["c", "b", "a"]);
    const film = { "annotation:x": une({ ou: { instant: 9 } }), "annotation:y": une({ ou: { instant: 1.5 } }) };
    expect(annotationsDe(film, "a.pdf").map((a) => a.id)).toEqual(["y", "x"]);
  });
  it("sans réponses, ou de travers, elle se lit quand même", () => {
    const { reponses: _, extrait: __, ...reste } = une();
    expect(annotationsDe({ "annotation:a": reste }, "a.pdf")[0]).toMatchObject({ reponses: [], extrait: "" });
  });
});

describe("un endroit se dit en court", () => {
  it.each([
    [{ page: 3 }, "p.3", "a/f.x p.3"],
    [{ page: 3, zone: [0, 0, 1, 1] as const }, "p.3", "a/f.x p.3"],
    [{ lignes: [2, 5] as const }, "Lignes 2 à 5", "a/f.x:L2-5"],
    [{ lignes: [2, 2] as const }, "Ligne 2", "a/f.x:L2"],
    [{ instant: 84.6 }, "1:24", "a/f.x 1:24"],
    [{ zone: [0, 0, 1, 1] as const }, "Zone", "a/f.x (zone)"],
    [{}, "Tout", "a/f.x"],
  ])("%j", (ou, lieu, titre) => {
    expect(lieuDe(ou as Annotation["ou"])).toBe(lieu);
    expect(etiquette("a/f.x", ou as Annotation["ou"])).toBe(titre);
  });
  it("et la pastille ramène au même endroit", () => {
    expect(lireEtiquette("a b/f.pdf p.3")).toEqual({ chemin: "a b/f.pdf", endroit: { page: 3 } });
    expect(lireEtiquette("film.mp4 1:24")).toEqual({ chemin: "film.mp4", endroit: { instant: 84 } });
    expect(lireEtiquette("i.png (zone)")).toEqual({ chemin: "i.png", endroit: {} });
    expect(lireEtiquette("a.pdf")).toBeNull();
    expect(lireEtiquette("a.pdf p.0")).toBeNull();
    expect(lireEtiquette("a.pdf p.3 bis")).toBeNull();
  });
});

describe("tracer une zone", () => {
  it("dans tous les sens, bornée à la page", () => {
    expect(zoneDe({ x: 0.1, y: 0.2 }, { x: 0.3, y: 0.6 })).toEqual([0.1, 0.2, 0.2, 0.4]);
    expect(zoneDe({ x: 0.3, y: 0.6 }, { x: 0.1, y: 0.2 })).toEqual([0.1, 0.2, 0.2, 0.4]);
    expect(zoneDe({ x: -1, y: 0.5 }, { x: 2, y: 3 })).toEqual([0, 0.5, 1, 0.5]);
  });
  it("un simple appui n'en est pas une", () => {
    expect(zoneDe({ x: 0.5, y: 0.5 }, { x: 0.509, y: 0.9 })).toBeNull();
    expect(zoneDe({ x: 0.5, y: 0.5 }, { x: 0.9, y: 0.509 })).toBeNull();
    expect(zoneDe({ x: 0.5, y: 0.5 }, { x: 0.51, y: 0.51 })).toEqual([0.5, 0.5, 0.01, 0.01]);
  });
});

describe("découper l'image", () => {
  it("en pixels de l'original, réduite si elle est trop grande", () => {
    expect(coupe([0.25, 0.5, 0.5, 0.25], 800, 400, 1000)).toEqual({ x: 200, y: 200, w: 400, h: 100, L: 400, H: 100 });
    expect(coupe([0, 0, 1, 1], 4000, 1000, 1000)).toEqual({ x: 0, y: 0, w: 4000, h: 1000, L: 1000, H: 250 });
    expect(coupe(undefined, 1000, 1000, 1000)).toEqual({ x: 0, y: 0, w: 1000, h: 1000, L: 1000, H: 1000 });
  });
  it("jamais vide", () => {
    expect(coupe([0, 0, 0.01, 1], 10, 5000, 1000)).toMatchObject({ L: 1, H: 1000 });
  });
});

describe("le texte d'une zone", () => {
  const m = (x: number, y: number, texte: string, w = 0.4) => ({ x, y, w, h: 0.02, texte });
  it("ligne par ligne, de gauche à droite", () => {
    const l = [m(0.5, 0.1, "droite"), m(0.05, 0.1, "gauche"), m(0.05, 0.2, "dessous"), m(0.05, 0.9, "loin")];
    expect(texteDansZone(l, [0, 0, 1, 0.5])).toBe("gauche droite\ndessous");
  });
  it("les mots coupés par le bord restent entiers, les autres non", () => {
    // Dix-neuf caractères sur toute la largeur : la zone en prend le milieu.
    expect(texteDansZone([m(0, 0.1, "un deux trois quatre", 1)], [0.2, 0, 0.3, 1])).toBe("deux trois");
  });
  it("une ligne à peine effleurée n'y est pas", () => {
    expect(texteDansZone([m(0, 0.1, "a")], [0, 0.111, 1, 0.5])).toBe("");
    expect(texteDansZone([m(0, 0.1, "a")], [0, 0.11, 1, 0.5])).toBe("a");
    expect(texteDansZone([m(0.5, 0.1, "a")], [0, 0, 0.5, 1])).toBe("");
  });
  it("sans zone, toute la page ; les blancs ne comptent pas", () => {
    expect(texteDansZone([m(0, 0.1, "a"), m(0.4, 0.1, " "), m(0.5, 0.1, "b")])).toBe("a b");
  });
});

it("un extrait s'arrête à deux mille caractères", () => {
  expect(couper(` ${"a".repeat(2000)} `)).toHaveLength(2000);
  expect(couper("a".repeat(2001))).toBe(`${"a".repeat(1999)}…`);
});

it("une annotation hors du fichier est d'une ancienne version", () => {
  expect(estAncienne({ page: 4 }, { pages: 3 })).toBe(true);
  expect(estAncienne({ page: 3 }, { pages: 3 })).toBe(false);
  expect(estAncienne({ page: 3 }, {})).toBe(false);
  expect(estAncienne({ lignes: [5, 6] }, { lignes: 4 })).toBe(true);
  expect(estAncienne({ lignes: [4, 6] }, { lignes: 4 })).toBe(false);
  expect(estAncienne({ instant: 9.1 }, { duree: 9 })).toBe(true);
  expect(estAncienne({ instant: 9 }, { duree: 9 })).toBe(false);
  expect(estAncienne({}, { pages: 1 })).toBe(false);
});

it("choisir dans un document rendu prend les lignes de ses blocs", () => {
  const texte = "# Un\n\ndeux\nsuite\n\n\n- trois\n";
  expect(lignesDuDocument([1, 3, 7], 3, 3, texte)).toEqual({ de: 3, a: 4 });
  expect(lignesDuDocument([1, 3, 7], 1, 3, texte)).toEqual({ de: 1, a: 4 });
  expect(lignesDuDocument([1, 3, 7], 7, 7, texte)).toEqual({ de: 7, a: 7 });
  expect(lignesDuDocument([1, 3, 7], 7, 3, texte)).toEqual({ de: 3, a: 7 });
});

it("un agent reçoit la remarque, son extrait et de quoi répondre", () => {
  expect(versAgent("x1", une({ extrait: "le texte" }))).toEqual({
    id: "annotation:x1",
    kind: "code",
    title: "a.pdf p.1",
    text: "le texte\n(Annotation x1 : repondre_annotation y répond ou la résout.)",
  });
  expect(versAgent("x1", une()).text).toBe("(Annotation x1 : repondre_annotation y répond ou la résout.)");
});

describe("les cas limites", () => {
  it("sans texte ou sans date, ce n'est pas une annotation", () => {
    const { texte: _, ...sansTexte } = une();
    const { quand: __, ...sansDate } = une();
    expect(annotationsDe({ "annotation:a": sansTexte, "annotation:b": sansDate }, "a.pdf")).toEqual([]);
  });
  it("les résolues aussi suivent l'ordre du fichier", () => {
    const r = (page: number) => une({ ou: { page }, etat: "resolue" });
    const etat = { "annotation:a": r(3), "annotation:b": r(1), "annotation:c": r(2), "annotation:d": une({ ou: { page: 9 } }) };
    expect(annotationsDe(etat, "a.pdf").map((a) => a.id)).toEqual(["d", "b", "c", "a"]);
  });
  it("un extrait juste à la taille reste entier", () => {
    expect(couper("a".repeat(2000))).toBe("a".repeat(2000));
  });
  it("un endroit se rejoint avec ce qu'on en sait, et rien d'autre", () => {
    expect(versEndroit({ page: 2, zone: [0, 0, 1, 1] })).toStrictEqual({ page: 2 });
    expect(versEndroit({ lignes: [2, 5] })).toStrictEqual({ lignes: { de: 2, a: 5 } });
    expect(versEndroit({ instant: 0 })).toStrictEqual({ instant: 0 });
    expect(versEndroit({})).toStrictEqual({});
  });
  it("les longs instants se relisent", () => {
    expect(lireEtiquette("f 12:34")?.endroit).toEqual({ instant: 754 });
    expect(lireEtiquette("f 12:05:05")?.endroit).toEqual({ instant: 43_505 });
  });
  it("les morceaux d'une page se rangent de haut en bas", () => {
    const m = (y: number, texte: string) => ({ x: 0, y, w: 0.4, h: 0.02, texte });
    expect(texteDansZone([m(0.5, "bas"), m(0.1, "haut"), m(0.3, "milieu")])).toBe("haut\nmilieu\nbas");
    expect(texteDansZone([m(0.1, "a"), m(0.115, "b")])).toBe("a\nb");
    expect(texteDansZone([m(0.25, "a")], [0, 0, 1, 0.26])).toBe("a");
  });
  it("un bloc blanc garde sa ligne, une ligne d'espaces ne compte pas", () => {
    expect(lignesDuDocument([1], 1, 1, "\n\n")).toEqual({ de: 1, a: 1 });
    expect(lignesDuDocument([1], 1, 1, "a\n  \n")).toEqual({ de: 1, a: 1 });
  });
});
