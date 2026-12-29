import { describe, expect, it } from "vitest";

import * as I from "./image";

const carte = (etat: unknown, parametres: unknown = { chemin: "photos/chat.png" }) => ({ etat, parametres });

describe("la carte", () => {
  it("se reconnaît à son manifeste", () => {
    expect(I.estCarteImage({ manifeste: { image: true } })).toBe(true);
    for (const manifeste of [{ image: 1 }, { fichier: true }, null, undefined]) expect(I.estCarteImage({ manifeste })).toBe(false);
  });

  it("dit le chemin d'avant, s'il y en a un autre", () => {
    expect(I.cheminAvant(carte({ avant: " photos/chien.png " }))).toBe("photos/chien.png");
    for (const etat of [{ avant: "photos/chat.png" }, { avant: "  " }, { avant: 3 }, {}, null, undefined]) expect(I.cheminAvant(carte(etat))).toBeNull();
  });

  it("prend le nom de son image, sauf si l'humain l'a nommée", () => {
    expect(I.titreImage("Image", null, "a/b.png")).toBe("b.png");
    expect(I.titreImage(" Image ", "a/a.png", "a/b.png")).toBe("b.png");
    expect(I.titreImage("a.png", "a/a.png", "a/b.png")).toBe("b.png");
    expect(I.titreImage("", null, "b.png")).toBe("b.png");
    expect(I.titreImage("Affiche", "a.png", "b.png")).toBeNull();
    expect(I.titreImage("b.png", null, "b.png")).toBeNull();
  });

  it("propose les images, remplace celles qu'elle sait écrire", () => {
    for (const c of ["a.png", "a.JPG", "b/a.jpeg", "a.webp", "a.gif", "a.bmp", "a.tif", "a.tiff"]) expect(I.estImage(c), c).toBe(true);
    for (const c of ["a.svg", "a.txt", "png", "a.png.txt", "a.pngx"]) expect(I.estImage(c), c).toBe(false);
    for (const c of ["a.png", "a.JPG", "b/a.jpeg", "a.webp"]) expect(I.seRemplace(c), c).toBe(true);
    for (const c of ["a.gif", "a.bmp", "a.tiff", "a.pngx", "apng"]) expect(I.seRemplace(c), c).toBe(false);
    expect(["a.jpg", "a.JPEG", "a.png", "a.jpgx", "ajpg"].map(I.estJpeg)).toEqual([true, true, false, false, false]);
  });
});

describe("la pile", () => {
  const lire = (...operations: unknown[]) => I.lirePile(carte({ operations }));

  it("se lit telle quelle quand elle est bonne", () => {
    const pile = [
      { op: "recadrer", zone: [0.1, 0.2, 0.3, 0.4] },
      { op: "tourner", degres: -90 },
      { op: "retourner", sens: "vertical" },
      { op: "redimensionner", largeur: 800 },
      { op: "redimensionner", hauteur: 600 },
      { op: "lumiere", exposition: 10, contraste: -5, ombres: 1, hautesLumieres: 2, zone: [0, 0, 1, 1] },
      { op: "couleurs", saturation: -100, temperature: 20, masquee: true },
      { op: "nettete", force: 30 },
      { op: "flou", force: 20, zone: [0, 0, 0.5, 0.5] },
      { op: "cacher", zone: [0, 0, 0.5, 0.5], couleur: "#12ab34" },
      { op: "fondTransparent", couleur: "#ffffff", tolerance: 0 },
      { op: "fondUni", couleur: "#ffffff" },
    ];
    expect(lire(...pile)).toEqual(pile);
  });

  it("ramène un réglage dans ses bornes et oublie ce qui n'en est pas un", () => {
    expect(lire({ op: "lumiere", exposition: 400, contraste: "10", ombres: NaN, inconnu: 3 })).toEqual([{ op: "lumiere", exposition: 100 }]);
    expect(lire({ op: "lumiere", exposition: -400, masquee: "oui" })).toEqual([{ op: "lumiere", exposition: -100 }]);
    expect(lire({ op: "tourner", degres: 200 }, { op: "tourner", degres: -200 }, { op: "tourner" })).toEqual([
      { op: "tourner", degres: 180 },
      { op: "tourner", degres: -180 },
      { op: "tourner", degres: 0 },
    ]);
    expect(lire({ op: "nettete", force: -3 }, { op: "flou", force: 300 }, { op: "flou" })).toEqual([
      { op: "nettete", force: 0 },
      { op: "flou", force: 100 },
      { op: "flou", force: 0 },
    ]);
    expect(lire({ op: "redimensionner", largeur: 0, hauteur: 99_999 }, { op: "redimensionner", largeur: 10.6 })).toEqual([
      { op: "redimensionner", largeur: 1, hauteur: 10_000 },
      { op: "redimensionner", largeur: 11 },
    ]);
    expect(lire({ op: "fondTransparent", tolerance: 150, couleur: "rouge" })).toEqual([{ op: "fondTransparent", tolerance: 100 }]);
  });

  it("garde une zone dans l'image, et laisse une zone illisible", () => {
    expect(lire({ op: "flou", force: 5, zone: [0.8, -1, 0.5, 3] })).toEqual([{ op: "flou", force: 5, zone: [0.8, 0, 0.2, 1] }]);
    for (const zone of [[0, 0, 1], [0, 0, 1, 1, 1], [0, 0, "1", 1], [0, 0, 0, 1], [0, 0, 1, -1], [1, 0, 1, 1], [0, 1, 1, 1], "0", null])
      expect(lire({ op: "flou", force: 5, zone }), JSON.stringify(zone)).toEqual([{ op: "flou", force: 5 }]);
  });

  it("passe ce qui ne se comprend pas", () => {
    expect(
      lire(
        null,
        "flou",
        3,
        {},
        { op: "inconnue" },
        { op: "toString" },
        { op: "recadrer" },
        { op: "cacher", zone: [0, 0] },
        { op: "retourner", sens: "biais" },
        { op: "redimensionner" },
        { op: "fondUni" },
        { op: "redimensionner", largeur: "800" },
        { op: "fondUni", couleur: ["#ffffff"] },
        { op: "fondUni", couleur: "#fff" },
        { op: "fondUni", couleur: "x#ffffff" },
        { op: "fondUni", couleur: "#ffffffx" },
        { op: "tourner", degres: 5 },
      ),
    ).toEqual([{ op: "tourner", degres: 5 }]);
    for (const etat of [{ operations: "flou" }, { operations: { 0: {} } }, {}, null, undefined]) expect(I.lirePile(carte(etat))).toEqual([]);
  });

  it("s'arrête à 50 opérations", () => {
    const pile = lire(...Array.from({ length: 60 }, (_, i) => ({ op: "tourner", degres: i })));
    expect(pile).toHaveLength(50);
    expect(pile.at(-1)).toEqual({ op: "tourner", degres: 49 });
    expect(I.ajouter(pile, I.opNeuve("flou"))).toBeNull();
    expect(I.ajouter(pile.slice(1), I.opNeuve("flou"))).toHaveLength(50);
  });

  it("s'augmente, se règle, se masque, se déplace, se retire, sans toucher l'ancienne", () => {
    const [a, b]: I.Operation[] = [{ op: "tourner", degres: 90 }, { op: "lumiere", exposition: 10, zone: [0, 0, 0.5, 0.5] }];
    const pile = Object.freeze([a, b]) as I.Operation[];
    expect(I.ajouter(pile, { op: "flou", force: 1 })).toEqual([a, b, { op: "flou", force: 1 }]);
    expect(I.regler(pile, 1, { contraste: 5 })).toEqual([a, { ...b, contraste: 5 }]);
    expect(I.regler(pile, 1, { zone: undefined })).toEqual([a, { op: "lumiere", exposition: 10 }]);
    expect("zone" in I.regler(pile, 1, { zone: undefined })[1]).toBe(false);
    const masquee = I.masquer(pile, 0);
    expect(masquee).toEqual([{ ...a, masquee: true }, b]);
    expect("masquee" in I.masquer(masquee, 0)[0]).toBe(false);
    expect(I.deplacer(pile, 1, -1)).toEqual([b, a]);
    expect(I.deplacer(pile, 1, 1)).toEqual([a, b]);
    expect(I.retirer(pile, 0)).toEqual([b]);
  });

  it("n'envoie que ce qui se voit et change l'image", () => {
    const pile: I.Operation[] = [
      { op: "tourner", degres: 0 },
      { op: "tourner", degres: 90, masquee: true },
      { op: "lumiere", exposition: 0 },
      { op: "lumiere", hautesLumieres: 3 },
      { op: "fondTransparent", tolerance: 15 },
    ];
    expect(I.aEnvoyer(pile)).toEqual([{ op: "lumiere", hautesLumieres: 3 }, { op: "fondTransparent", tolerance: 15 }]);
  });

  it("sait ce qui ne change rien", () => {
    const rien: I.Operation[] = [
      { op: "tourner", degres: 0 },
      { op: "lumiere", exposition: 0, zone: [0, 0, 1, 1] },
      { op: "couleurs" },
      { op: "nettete", force: 0 },
      { op: "flou", force: 0 },
      { op: "recadrer", zone: [0, 0, 1, 1] },
    ];
    for (const o of rien) expect(I.sansEffet(o), o.op).toBe(true);
    const change: I.Operation[] = [
      { op: "tourner", degres: 1 },
      { op: "retourner", sens: "horizontal" },
      { op: "redimensionner", largeur: 3 },
      { op: "lumiere", ombres: -1 },
      { op: "couleurs", temperature: 1 },
      { op: "nettete", force: 1 },
      { op: "recadrer", zone: [0, 0, 1, 0.9] },
      { op: "recadrer", zone: [0, 0, 0.9, 1] },
      { op: "cacher", zone: [0, 0, 1, 1] },
      { op: "fondTransparent" },
      { op: "fondUni", couleur: "#ffffff" },
    ];
    for (const o of change) expect(I.sansEffet(o), JSON.stringify(o)).toBe(false);
  });
});

describe("chaque opération", () => {
  it("a un nom, une aide, une icône et des valeurs de départ qui se relisent", () => {
    expect(I.OPERATIONS.map((o) => o.nom)).toEqual([
      "Recadrer", "Tourner", "Retourner", "Redimensionner", "Lumière", "Couleurs", "Netteté", "Flou", "Cacher", "Fond transparent", "Fond uni",
    ]);
    for (const { op, aide } of I.OPERATIONS) {
      expect(aide).toMatch(/\.$/);
      const neuve = I.opNeuve(op, { w: 640, h: 480 });
      expect(neuve.op).toBe(op);
      expect(I.lirePile(carte({ operations: [neuve] })), op).toEqual([neuve]);
    }
    expect(I.nomDeOp("hautes" as never)).toBe("Retouche");
    expect(I.nomDeOp("lumiere")).toBe("Lumière");
  });

  it("commence sans surprise : un geste clair fait effet, un curseur part de zéro", () => {
    expect(I.opNeuve("tourner")).toEqual({ op: "tourner", degres: 90 });
    expect(I.opNeuve("retourner")).toEqual({ op: "retourner", sens: "horizontal" });
    expect(I.opNeuve("redimensionner", { w: 640, h: 480 })).toEqual({ op: "redimensionner", largeur: 640 });
    expect(I.opNeuve("redimensionner", { w: 20_000, h: 480 })).toEqual({ op: "redimensionner", largeur: 10_000 });
    expect(I.opNeuve("redimensionner")).toEqual({ op: "redimensionner", largeur: 1600 });
    expect(I.opNeuve("lumiere")).toEqual({ op: "lumiere" });
    expect(I.opNeuve("couleurs")).toEqual({ op: "couleurs" });
    expect(I.opNeuve("nettete")).toEqual({ op: "nettete", force: 30 });
    expect(I.opNeuve("flou")).toEqual({ op: "flou", force: 10 });
    expect(I.opNeuve("recadrer")).toEqual({ op: "recadrer", zone: [0.1, 0.1, 0.8, 0.8] });
    expect(I.opNeuve("cacher")).toEqual({ op: "cacher", zone: [0.35, 0.35, 0.3, 0.3] });
    expect(I.opNeuve("fondTransparent")).toEqual({ op: "fondTransparent" });
    expect(I.opNeuve("fondUni")).toEqual({ op: "fondUni", couleur: I.BLANC });
  });

  it("se résume en quelques mots", () => {
    const dit: [I.Operation, string][] = [
      [{ op: "recadrer", zone: [0, 0, 0.504, 0.25] }, "50 % × 25 %"],
      [{ op: "tourner", degres: 90 }, "90°"],
      [{ op: "tourner", degres: -12.5 }, "−12,5°"],
      [{ op: "retourner", sens: "horizontal" }, "gauche et droite"],
      [{ op: "retourner", sens: "vertical" }, "haut et bas"],
      [{ op: "redimensionner", largeur: 800 }, "800 px de large"],
      [{ op: "redimensionner", hauteur: 600 }, "600 px de haut"],
      [{ op: "redimensionner", largeur: 800, hauteur: 600 }, "800 × 600 px"],
      [{ op: "lumiere", exposition: 20, contraste: -10, ombres: 0 }, "exposition +20, contraste −10"],
      [{ op: "lumiere", hautesLumieres: 5, ombres: 4, zone: [0, 0, 1, 1] }, "ombres +4, hautes lumières +5, dans une zone"],
      [{ op: "couleurs" }, "sans effet"],
      [{ op: "couleurs", saturation: -100 }, "noir et blanc"],
      [{ op: "couleurs", saturation: -99, temperature: 1 }, "saturation −99, température +1"],
      [{ op: "couleurs", temperature: -100 }, "température −100"],
      [{ op: "nettete", force: 30 }, "force 30"],
      [{ op: "flou", force: 0 }, "sans effet"],
      [{ op: "flou", force: 10, zone: [0, 0, 1, 1] }, "force 10, dans une zone"],
      [{ op: "cacher", zone: [0, 0, 0.5, 0.1] }, "50 % × 10 %"],
      [{ op: "fondTransparent" }, "couleur des bords"],
      [{ op: "fondTransparent", couleur: "#12ab34" }, "#12ab34"],
      [{ op: "fondUni", couleur: "#ffffff" }, "#ffffff"],
    ];
    for (const [o, mots] of dit) expect(I.resumer(o)).toBe(mots);
  });
});

describe("de petits calculs", () => {
  it("un quart de tour s'ajoute, dans les bornes", () => {
    expect([I.tournerDe(0, 90), I.tournerDe(90, 90), I.tournerDe(-90, -90), I.tournerDe(10, -90), I.tournerDe(100, 90), I.tournerDe(-100, -90)]).toEqual([
      90, 180, 180, -80, -170, 170,
    ]);
  });

  it("propose un nom à côté, d'un format qui s'écrit", () => {
    expect(I.nomVoisin("a/chat.png")).toBe("a/chat-2.png");
    expect(I.nomVoisin("chat.v1.JPG")).toBe("chat.v1-2.JPG");
    expect(I.nomVoisin("a.b/chat.gif")).toBe("a.b/chat-2.png");
  });

  it("dit pourquoi un nom ne va pas", () => {
    expect(I.fauteNom(" ")).toBe("Donne un nom au fichier.");
    expect(I.fauteNom("a.gif")).toBe("Termine le nom par .png, .jpg ou .webp : ce sont les formats que Binome écrit.");
    expect(I.fauteNom(" a.webp ")).toBeNull();
  });
});

describe("une zone", () => {
  const T = { w: 400, h: 200 };

  it("se trace d'un point à l'autre, dans tous les sens", () => {
    expect(I.tracer({ x: 0.2, y: 0.6 }, { x: 0.6, y: 0.1 })).toEqual([0.2, 0.1, 0.4, 0.5]);
    expect(I.tracer({ x: 0.2, y: 0.2 }, { x: 0.205, y: 0.9 })).toBeNull();
    expect(I.tracer({ x: 0.5, y: 0.5 }, { x: 4, y: -4 })).toEqual([0.5, 0, 0.5, 0.5]);
  });

  it("se trace aux proportions voulues, sans sortir", () => {
    // Un carré de l'image (2 fois plus large que haute) : deux fois plus haut en parts.
    const r = I.enParts(1, T);
    expect(r).toBe(0.5);
    expect(I.tracer({ x: 0.1, y: 0.1 }, { x: 0.3, y: 0.2 }, r)).toEqual([0.1, 0.1, 0.2, 0.4]);
    expect(I.tracer({ x: 0.1, y: 0.1 }, { x: 0.2, y: 0.7 }, r)).toEqual([0.1, 0.1, 0.3, 0.6]);
    expect(I.tracer({ x: 0.5, y: 0.5 }, { x: 0, y: 0.4 }, r)).toEqual([0.25, 0, 0.25, 0.5]);
    expect(I.tracer({ x: 0.9, y: 0.1 }, { x: 0.95, y: 0.9 }, r)).toEqual([0.9, 0.1, 0.1, 0.2]);
    // Arrêtée par chacun des quatre bords.
    expect(I.tracer({ x: 0.1, y: 0.1 }, { x: 0, y: 0.9 }, r)).toEqual([0, 0.1, 0.1, 0.2]);
    expect(I.tracer({ x: 0.5, y: 0.3 }, { x: 0.9, y: 0.1 }, r)).toEqual([0.5, 0, 0.15, 0.3]);
    expect(I.tracer({ x: 0.1, y: 0.7 }, { x: 0.9, y: 0.9 }, r)).toEqual([0.1, 0.7, 0.15, 0.3]);
    // Un trait tout droit va vers la droite, ou vers le bas.
    expect(I.tracer({ x: 0.2, y: 0.2 }, { x: 0.2, y: 0.4 }, r)).toEqual([0.2, 0.2, 0.1, 0.2]);
    expect(I.tracer({ x: 0.2, y: 0.2 }, { x: 0.3, y: 0.2 }, r)).toEqual([0.2, 0.2, 0.1, 0.2]);
    expect(I.tracer({ x: 0.5, y: 0.5 }, { x: 0.5, y: 0.5 }, r)).toBeNull();
  });

  it("se déplace sans sortir ni changer de taille", () => {
    expect(I.glisser([0.2, 0.2, 0.5, 0.5], 0.1, -0.1)).toEqual([0.3, 0.1, 0.5, 0.5]);
    expect(I.glisser([0.2, 0.2, 0.5, 0.5], 1, 1)).toEqual([0.5, 0.5, 0.5, 0.5]);
    expect(I.glisser([0.2, 0.2, 0.5, 0.5], -1, -1)).toEqual([0, 0, 0.5, 0.5]);
  });

  it("se tire par un coin, l'opposé ne bouge pas", () => {
    const z: I.Zone = [0.2, 0.2, 0.4, 0.4];
    expect(I.coinOppose(z, 0)).toEqual({ x: 0.6000000000000001, y: 0.6000000000000001 });
    expect(I.coinOppose(z, 1)).toEqual({ x: 0.2, y: 0.6000000000000001 });
    expect(I.coinOppose(z, 2)).toEqual({ x: 0.6000000000000001, y: 0.2 });
    expect(I.coinOppose(z, 3)).toEqual({ x: 0.2, y: 0.2 });
  });

  it("prend des proportions autour de son milieu, la plus grande qui tienne", () => {
    expect(I.auxProportions([0, 0, 1, 1], 0.5)).toEqual([0.25, 0, 0.5, 1]);
    expect(I.auxProportions([0, 0, 0.5, 1], 2)).toEqual([0, 0.375, 0.5, 0.25]);
    expect(I.auxProportions([0.1, 0.1, 0.4, 0.4], 1)).toEqual([0.1, 0.1, 0.4, 0.4]);
  });

  it("propose les proportions courantes", () => {
    expect(I.PROPORTIONS.map((p) => p.id)).toEqual(["libre", "origine", "1:1", "4:3", "3:2", "16:9", "3:4", "2:3", "9:16"]);
    expect(I.rapportDe("libre", T)).toBeNull();
    expect(I.rapportDe("origine", T)).toBe(1);
    expect(I.rapportDe("1:1", T)).toBe(0.5);
    expect(I.rapportDe("16:9", T)).toBeCloseTo(16 / 9 / 2);
    expect(I.rapportDe("9:16", T)).toBeCloseTo(9 / 16 / 2);
    expect(I.rapportDe("inconnues", T)).toBeNull();
    for (const p of I.PROPORTIONS) expect(p.libelle).not.toBe("");
  });

  it("se règle au clavier, champ par champ, en pour cent", () => {
    const z: I.Zone = [0.2, 0.2, 0.5, 0.5];
    expect(I.CHAMPS_ZONE.map((c) => c.nom)).toEqual(["Gauche", "Haut", "Largeur", "Hauteur"]);
    expect(I.enPourCent(0.12345)).toBe(12.3);
    expect(I.poserChamp(z, 0, 30)).toEqual([0.3, 0.2, 0.5, 0.5]);
    // Trop à droite : elle rétrécit, sans disparaître.
    expect(I.poserChamp(z, 0, 80)).toEqual([0.8, 0.2, 0.2, 0.5]);
    expect(I.poserChamp(z, 1, 100)).toEqual([0.2, 0.99, 0.5, 0.01]);
    expect(I.poserChamp(z, 2, 90)).toEqual([0.2, 0.2, 0.8, 0.5]);
    expect(I.poserChamp(z, 3, 0)).toEqual([0.2, 0.2, 0.5, 0.01]);
    expect(I.poserChamp(z, 3, 12.5)).toEqual([0.2, 0.2, 0.5, 0.125]);
  });
});

describe("ce qui part, et où", () => {
  const loin = { id: "a", nom: "OpenAI", modele: "m", local: false, cle: true };
  const ici = { ...loin, nom: "Mon PC", local: true, cle: false };

  it("nomme le service, ou dit que rien ne sort", () => {
    expect(I.ceQuiPart(ici, "image")).toBe("Tout reste sur ce PC.");
    expect(I.ceQuiPart(loin, "description")).toBe("Ta description part vers «\u00a0OpenAI\u00a0», qui peut la facturer.");
    expect(I.ceQuiPart(loin, "image")).toBe("Ta consigne et toute l'image partent vers «\u00a0OpenAI\u00a0», qui peut les facturer.");
    expect(I.ceQuiPart(loin, "zone")).toBe(
      "Ta consigne et un carré autour de la zone (toute l'image si la zone est trop grande) partent vers «\u00a0OpenAI\u00a0», qui peut les facturer.",
    );
  });

  it("garde le modèle choisi tant qu'il existe, sinon le premier", () => {
    const l = [loin, { ...ici, id: "b" }];
    expect(I.modeleChoisi(l, "b")).toBe(l[1]);
    expect(I.modeleChoisi(l, "z")).toBe(loin);
    expect(I.modeleChoisi(l, null)).toBe(loin);
    expect(I.modeleChoisi([], "b")).toBeNull();
  });
});

describe("les travaux", () => {
  const t = (id: string, plus: Partial<I.Travail> = {}): I.Travail => ({
    id, carte: "c", quoi: "creer", texte: "un chat", etape: "Le modèle dessine…", depuis: "2026-12-28T10:00:00Z", etat: "encours", chemin: null, raison: null, ...plus,
  });

  it("le nouveau vient en tête, une étape remplace la précédente", () => {
    const l = [t("1"), t("2")];
    expect(I.recevoirTravail(l, t("3")).map((x) => x.id)).toEqual(["3", "1", "2"]);
    expect(I.recevoirTravail(l, t("2", { etat: "fini" }))).toEqual([l[0], t("2", { etat: "fini" })]);
  });

  it("une réponse en retard ne ranime pas un travail terminé", () => {
    const [enCours, rate] = [t("1"), t("1", { etat: "erreur", raison: "non" })];
    const l = [rate, t("2")];
    expect(I.recevoirTravail(l, enCours)).toEqual(l);
    expect(I.relireTravaux(l, [t("3"), enCours])).toEqual([t("3"), rate]);
    // Une étape suivante remplace la précédente ; ce que le moteur a oublié s'en va.
    const etape = t("2", { etape: "Le script tourne…" });
    expect(I.recevoirTravail(l, etape)).toEqual([rate, etape]);
    expect(I.relireTravaux(l, [etape])).toEqual([etape]);
  });

  it("la carte montre le sien : en cours, ou le dernier s'il a échoué", () => {
    const enCours = t("1");
    const rate = t("2", { etat: "erreur", raison: "non" });
    expect(I.travailDe([t("0", { carte: "autre" }), rate, enCours], "c")).toBe(enCours);
    expect(I.travailDe([rate, t("3", { etat: "fini" })], "c")).toBe(rate);
    // Depuis l'échec, un autre a réussi : il ne dit plus rien d'utile.
    expect(I.travailDe([t("3", { etat: "fini" }), rate], "c")).toBeNull();
    expect(I.travailDe([t("0", { carte: null })], "c")).toBeNull();
    expect(I.travailDe([], "c")).toBeNull();
  });

  it("se disent, avec le temps passé", () => {
    expect(I.echecDe(t("1", { quoi: "creer" }))).toBe("L'image n'a pas été créée");
    expect(I.echecDe(t("1", { quoi: "modifier" }))).toBe("L'image n'a pas été modifiée");
    expect(I.echecDe(t("1", { quoi: "script" }))).toBe("Le script n'a pas abouti");
    const depuis = "2026-12-28T10:00:00Z";
    expect(I.dureeDe(depuis, Date.parse(depuis) + 84_500)).toBe("1:24");
    // L'horloge du moteur peut avancer sur celle-ci.
    expect(I.dureeDe(depuis, Date.parse(depuis) - 5_000)).toBe("0:00");
    expect(I.dureeDe("hier", 0)).toBe("");
  });
});

describe("les réglages d'un modèle", () => {
  it("trois départs, sans nom de modèle figé", () => {
    expect(I.DEPARTS.map((d) => [d.nom, d.sorte, d.adresse])).toEqual([
      ["OpenAI", "openai", "https://api.openai.com/v1"],
      ["Google Gemini", "gemini", "https://generativelanguage.googleapis.com/v1beta"],
      ["Sur ce PC", "openai", "http://127.0.0.1:1234/v1"],
    ]);
    expect(I.DEPARTS.map((d) => d.cle)).toEqual([true, true, false]);
    for (const d of I.DEPARTS) expect(d).not.toHaveProperty("modele");
  });

  it("donne un id lisible et libre", () => {
    const l = [{ id: "openai" }, { id: "openai-2" }];
    expect(I.idModele("Google Gemini", l)).toBe("google-gemini");
    expect(I.idModele("OpenAI", l)).toBe("openai-3");
    expect(I.idModele("  Été à la mer !  ", [])).toBe("ete-a-la-mer");
    expect(I.idModele("???", [])).toBe("modele");
    expect(I.idModele("a".repeat(80), [])).toBe("a".repeat(40));
  });

  it("propose d'abord les modèles dont le nom parle d'images", () => {
    expect(I.rangerModeles(["z", "gpt-image", "a", "Image-2", "a"])).toEqual(["gpt-image", "Image-2", "a", "z"]);
  });

  it("vérifie la saisie avant de l'envoyer", () => {
    const bon: I.ModeleImage = { id: "a", nom: "OpenAI", sorte: "openai", adresse: "https://api.openai.com/v1", modele: "m" };
    expect(I.fauteModele(bon)).toBeNull();
    expect(I.fauteModele({ ...bon, nom: " " })).toBe("Donne un nom à ce modèle.");
    for (const adresse of ["", "api.openai.com", "ftp://a", "x https://a", "https://"]) expect(I.fauteModele({ ...bon, adresse })).toBe("L'adresse commence par https:// (ou http:// sur ce PC et le réseau local).");
    expect(I.fauteModele({ ...bon, adresse: "http://127.0.0.1:1234/v1" })).toBeNull();
    expect(I.fauteModele({ ...bon, modele: "" })).toBe("Choisis un modèle : « Essayer » demande au serveur ceux qu'il a.");
    expect(I.fauteModele({ ...bon, modele: " " })).not.toBeNull();
    expect(I.fauteModele({ ...bon, modele: "" }, true)).toBeNull();
  });
});

describe("ce que montre la carte", () => {
  it("dit chaque retouche, chaque format et chaque départ", () => {
    expect(I.OPERATIONS.map((o) => o.icone)).toEqual(["cadre", "recharger", "colonnes", "agrandir", "idee", "palette", "plan", "oeil", "rectangle", "gomme", "image"]);
    expect(I.FORMATS).toEqual([
      { id: "carre", libelle: "Carré" },
      { id: "paysage", libelle: "Paysage" },
      { id: "portrait", libelle: "Portrait" },
    ]);
    // Un service dit qu'il faut une clé ; le serveur d'ici, que rien ne sort.
    expect(I.DEPARTS.map((d) => /clé d'API/.test(d.aide))).toEqual([true, true, false]);
    expect(I.DEPARTS[2].aide).toMatch(/rien ne sort du PC/);
    expect([I.NOIR, I.VERSION_GARDEE]).toEqual(["#" + "0".repeat(6), 5_242_880]);
  });

  it("recadre sans garder une couleur qui n'y sert à rien", () => {
    expect(I.lirePile({ etat: { operations: [{ op: "recadrer", zone: [0, 0, 1, 0.5], couleur: "#" + "f".repeat(6) }] } })).toEqual([{ op: "recadrer", zone: [0, 0, 1, 0.5] }]);
  });
});

describe("la dernière demande gagne", () => {
  const attente = () => {
    const l: { vu: string; finir: () => void }[] = [];
    return { l, faire: (vu: string) => new Promise<void>((finir) => l.push({ vu, finir })) };
  };
  const passer = () => new Promise((ok) => setTimeout(ok));

  it("une à la fois ; celles du milieu ne partent jamais", async () => {
    const { l, faire } = attente();
    const demander = I.uneALaFois(faire);
    demander("a");
    demander("b");
    demander("c");
    expect(l.map((x) => x.vu)).toEqual(["a"]);
    l[0].finir();
    await passer();
    expect(l.map((x) => x.vu)).toEqual(["a", "c"]);
    l[1].finir();
    await passer();
    expect(l).toHaveLength(2);
    demander("d");
    expect(l.map((x) => x.vu)).toEqual(["a", "c", "d"]);
  });

  it("un échec n'arrête pas les suivantes", async () => {
    const vus: string[] = [];
    const demander = I.uneALaFois(async (x: string) => {
      vus.push(x);
      throw new Error("non");
    });
    demander("a");
    demander("b");
    await passer();
    demander("c");
    await passer();
    expect(vus).toEqual(["a", "b", "c"]);
  });
});
