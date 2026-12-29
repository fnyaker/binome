import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { choisirLangue } from "./langues/langue";
import type { MessageBus } from "./sync";
import type { Changement, Version } from "./code";
import {
  type Infos,
  apresVersion,
  carteFichier,
  cheminFichier,
  estFichier,
  estTexte,
  garderVueFichier,
  instantLu,
  lienDe,
  lireInstant,
  modesDe,
  modeleFichier,
  montrerIci,
  rangees,
  titreFichier,
  versionRemise,
  vueFichierGardee,
} from "./fichier";

const carte = (chemin: unknown, canvas = "root") => ({ canvas, manifeste: { fichier: true }, parametres: { chemin } });

describe("la carte Fichier", () => {
  it("se reconnaît à son manifeste", () => {
    expect(estFichier({ manifeste: { fichier: true } })).toBe(true);
    for (const m of [{ fichier: "a.pdf" }, { code: true }, {}, null, undefined]) expect(estFichier({ manifeste: m })).toBe(false);
  });

  it("dit le fichier qu'elle montre", () => {
    expect(cheminFichier(carte("docs/a.md"))).toBe("docs/a.md");
    expect(cheminFichier(carte(" ./docs/a.md "))).toBe("docs/a.md");
    for (const c of ["", "  ", 3, undefined]) expect(cheminFichier(carte(c))).toBeNull();
    expect(cheminFichier({})).toBeNull();
  });

  it("se retrouve d'après son fichier, celle du canevas affiché d'abord", () => {
    const l = {
      code: { canvas: "root", manifeste: { code: true }, parametres: { chemin: "a.md" } },
      loin: carte("a.md", "autre"),
      autre: carte("b.md"),
      ici: carte("a.md"),
    };
    expect(carteFichier(l, "root", "a.md")).toBe("ici");
    expect(carteFichier(l, "ailleurs", "a.md")).toBe("loin");
    expect(carteFichier(l, "root", "c.md")).toBeNull();
  });

  it("prend le nom du fichier tant que l'humain ne lui en a pas donné un", () => {
    expect(titreFichier("Fichier", null, "docs/plan.pdf")).toBe("plan.pdf");
    expect(titreFichier("  ", null, "docs/plan.pdf")).toBe("plan.pdf");
    expect(titreFichier("plan.pdf", "docs/plan.pdf", "b.md")).toBe("b.md");
    expect(titreFichier("Le plan du salon", "docs/plan.pdf", "b.md")).toBeNull();
    expect(titreFichier("plan.pdf", null, "b.md")).toBeNull();
    expect(titreFichier("b.md", "a/b.md", "b.md")).toBeNull();
  });
});

describe("les façons de montrer", () => {
  it("un texte qui se dessine se lit, se modifie, ou les deux", () => {
    expect(modesDe("markdown").map((m) => m.id)).toEqual(["rendu", "deux", "source"]);
    expect(modesDe("mermaid").map((m) => m.id)).toEqual(["rendu", "deux", "source"]);
    expect(modesDe("html").map((m) => m.id)).toEqual(["rendu", "source"]);
    for (const v of ["pdf", "texte", "image", "table"] as const) expect(modesDe(v)).toEqual([]);
  });

  it("l'éditeur ne sert qu'aux textes", () => {
    for (const v of ["markdown", "html", "mermaid", "texte"] as const) expect(estTexte(v)).toBe(true);
    for (const v of ["pdf", "table", "image", "modele", "autre"] as const) expect(estTexte(v)).toBe(false);
  });

  it("dit quel modèle montre une pièce ou un plan", () => {
    const i = (modele: string | null, chemin: string) => ({ modele, chemin }) as Infos;
    expect(modeleFichier(i("vue-3d", "a.step"))).toEqual({ id: "vue-3d", nom: "Vue 3D", ici: "dans Vue 3D" });
    expect(modeleFichier(i("vue-2d", "a.dxf"))?.nom).toBe("Vue 2D");
    expect(modeleFichier(i("electronique", "a.kicad_pcb"))?.nom).toBe("Électronique");
    expect(modeleFichier(i(null, "a"))).toBeNull();
    expect(modeleFichier(i("inconnu", "a"))).toBeNull();
  });
});

const evenement = (donnees: unknown, plus: Record<string, unknown> = {}, cartes = ["f"]): MessageBus =>
  ({ evenement: { sujet: "projet/fichier", horodatage: 1, de: { id: "x", nom: "X" }, donnees, ...plus }, cartes }) as MessageBus;

describe("aller à un endroit, sur le sujet projet/fichier", () => {
  it("seulement si c'est son fichier", () => {
    expect(montrerIci(evenement({ chemin: "a.pdf", page: 3 }), "f", "a.pdf")).toEqual({ page: 3 });
    expect(montrerIci(evenement({ chemin: "./a.pdf", page: 3 }), "f", "a.pdf")).toEqual({ page: 3 });
    expect(montrerIci(evenement({ chemin: "b.pdf", page: 3 }), "f", "a.pdf")).toBeNull();
    expect(montrerIci(evenement({ chemin: "a.pdf", page: 3 }, {}, ["g"]), "f", "a.pdf")).toBeNull();
    expect(montrerIci(evenement({ chemin: "a.pdf", page: 3 }, { de: { id: "f" } }), "f", "a.pdf")).toBeNull();
    expect(montrerIci(evenement({ chemin: "a.pdf" }, { sujet: "autre" }), "f", "a.pdf")).toBeNull();
    expect(montrerIci(evenement({ chemin: "a.pdf" }, { appel: 4 }), "f", "a.pdf")).toBeNull();
    expect(montrerIci(evenement(null), "f", "a.pdf")).toBeNull();
  });

  it("à la ligne, à l'instant, ou nulle part en particulier", () => {
    expect(montrerIci(evenement({ chemin: "a", ligne: 4, fin: 9 }), "f", "a")).toEqual({ lignes: { de: 4, a: 9 } });
    expect(montrerIci(evenement({ chemin: "a", ligne: 4, fin: 2 }), "f", "a")).toEqual({ lignes: { de: 4, a: 4 } });
    expect(montrerIci(evenement({ chemin: "a", instant: 0 }), "f", "a")).toEqual({ instant: 0 });
    expect(montrerIci(evenement({ chemin: "a", instant: -1, page: 0, ligne: 1.5 }), "f", "a")).toEqual({});
    expect(montrerIci(evenement({ chemin: "a", instant: "3", page: "2" }), "f", "a")).toEqual({});
  });
});

describe("un instant", () => {
  it("s'écrit comme sur un lecteur", () => {
    expect(instantLu(0)).toBe("0:00");
    expect(instantLu(84.9)).toBe("1:24");
    expect(instantLu(3600)).toBe("1:00:00");
    expect(instantLu(3599)).toBe("59:59");
    expect(instantLu(7505)).toBe("2:05:05");
  });
  it("et se relit", () => {
    expect(lireInstant("1:24")).toBe(84);
    expect(lireInstant("2:05:05")).toBe(7505);
    expect(lireInstant("0:00")).toBe(0);
    for (const x of ["", "84", "1:7", "1:60", "a:10", "1:24 "]) expect(lireInstant(x)).toBeNull();
  });
});

describe("un lien écrit dans un document", () => {
  it("part du dossier du document", () => {
    expect(lienDe("docs/a.md", "b.md")).toEqual({ chemin: "docs/b.md" });
    expect(lienDe("docs/a.md", "./img/x%20y.png")).toEqual({ chemin: "docs/img/x y.png" });
    expect(lienDe("docs/a.md", "../README.md#tests")).toEqual({ chemin: "README.md", ancre: "tests" });
    expect(lienDe("docs/a.md", "/src/a.rs")).toEqual({ chemin: "src/a.rs" });
    expect(lienDe("a.md", "#fin")).toEqual({ ancre: "fin" });
    expect(lienDe("/dossiers/Docs/a.md", "b.md")).toEqual({ chemin: "/dossiers/Docs/b.md" });
    expect(lienDe("/dossiers/Docs/a.md", "/b.md")).toEqual({ chemin: "/dossiers/Docs/b.md" });
  });
  it("mènent aussi à des lignes", () => {
    expect(lienDe("docs/a.md", "../src/a.rs:12")).toEqual({ chemin: "src/a.rs", lignes: { de: 12, a: 12 } });
    expect(lienDe("a.md", "mesure.py:3-19")).toEqual({ chemin: "mesure.py", lignes: { de: 3, a: 19 } });
    expect(lienDe("a.md", "src/a.rs#L3-L9")).toEqual({ chemin: "src/a.rs", lignes: { de: 3, a: 9 } });
    expect(lienDe("a.md", "src/a.rs#L30")).toEqual({ chemin: "src/a.rs", lignes: { de: 30, a: 30 } });
    // Un titre, un autre protocole, une ligne nulle n'en sont pas.
    expect(lienDe("a.md", "b.md#L3-suite")).toEqual({ chemin: "b.md", ancre: "L3-suite" });
    expect(lienDe("a.md", "#L3")).toEqual({ ancre: "L3" });
    for (const x of ["tel:612", "mesure.py:0", "javascript:a.b:3"]) expect(lienDe("a.md", x)).toBeNull();
  });
  it("ne sort pas du projet, et ne suit que les adresses du web", () => {
    expect(lienDe("a.md", "../b.md")).toBeNull();
    expect(lienDe("/dossiers/Docs/a.md", "../b.md")).toBeNull();
    expect(lienDe("/dossiers/Docs/a.md", "../../x/b.md")).toBeNull();
    expect(lienDe("a.md", "https://exemple.fr/x")).toEqual({ adresse: "https://exemple.fr/x" });
    expect(lienDe("a.md", "mailto:a@b.fr")).toEqual({ adresse: "mailto:a@b.fr" });
    for (const x of ["javascript:alert(1)", "JavaScript:alert(1)", "data:text/html,x", "file:///etc/passwd", "//exemple.fr/x", "", "%E0%A4%A"])
      expect(lienDe("a.md", x)).toBeNull();
  });
});

describe("les versions d'un fichier", () => {
  const c = (p: Partial<Changement>): Changement => ({ chemin: "a.md", genre: "modifie", plus: 1, moins: 0, garde: true, ...p });
  const v = (id: number, p: Partial<Changement> = {}): Version => ({
    id,
    quand: `2026-12-25T1${id}:00:00Z`,
    auteur: { sorte: "agent", id: "a", nom: "Assistant" },
    message: null,
    titre: "",
    fichiers: [c({ chemin: "autre.md", garde: false }), c(p)],
  });

  it("dit « par toi » à qui porte le nom gardé dans ce navigateur", () => {
    localStorage.setItem("binome.name", "Zoé");
    const r = {
      cote: "apres",
      version: { quand: "2020-03-02T10:00:00Z", auteur: { sorte: "humain", id: null, nom: "Zoé" } },
    } as unknown as Parameters<typeof apresVersion>[0];
    expect(apresVersion(r)).toMatch(/, par toi$/);
    localStorage.removeItem("binome.name");
  });

  it("la plus récente en haut, chacune avec ce qui se relit", () => {
    const l = rangees([v(3), v(2, { garde: false }), v(1, { genre: "cree" })], "a.md", true);
    expect(l.map((r) => [r.version.id, r.cote, r.garde, r.origine])).toEqual([
      [3, "apres", true, false],
      [2, "apres", false, false],
      [1, "apres", true, false],
    ]);
  });

  it("ce qu'il y avait avant la première se retrouve aussi", () => {
    const l = rangees([v(2), v(1)], "a.md", true);
    expect(l.at(-1)).toMatchObject({ cote: "avant", garde: true, origine: true });
    expect(l.at(-1)!.version.id).toBe(1);
    // Il en reste à charger : ce n'est pas encore la première.
    expect(rangees([v(2), v(1)], "a.md", false).some((r) => r.origine)).toBe(false);
    // Son contenu n'a pas été gardé.
    expect(rangees([v(1, { garde: false })], "a.md", true).some((r) => r.origine)).toBe(false);
    expect(rangees([], "a.md", true)).toEqual([]);
  });

  it("d'un fichier supprimé, on relit ce qu'il contenait", () => {
    expect(rangees([v(2, { genre: "supprime" }), v(1, { genre: "cree" })], "a.md", true).map((r) => r.cote)).toEqual(["avant", "apres"]);
  });

  it("se nomme par son heure et son auteur", () => {
    const ici = Date.parse("2026-12-25T12:30:00Z");
    const [r] = rangees([v(2)], "a.md", false);
    const heure = new Date(r.version.quand).toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
    expect(apresVersion(r, ici)).toBe(`Version de ${heure}, par Assistant`);
    const premier = rangees([v(1)], "a.md", true)[1];
    expect(apresVersion(premier, ici)).toBe("Avant le premier changement connu");
    expect(apresVersion(r, ici + 86_400_000)).toBe(`Version du 25 décembre 2026, ${heure}, par Assistant`);
    const vieille = { ...r, version: { ...r.version, quand: "2020-03-02T10:00:00Z", auteur: { sorte: "humain", id: null, nom: "Ada" } as const } };
    expect(apresVersion(vieille, ici)).toMatch(/^Version du 2 mars 2020, \d\d:\d\d, par Ada$/);
    const dehors = { ...r, version: { ...r.version, auteur: { sorte: "dehors", id: null, nom: "" } as const } };
    expect(apresVersion(dehors, ici)).toBe(`Version de ${heure}, hors de Binome`);
    const plusieurs = { ...r, version: { ...r.version, auteur: { sorte: "agent", id: null, nom: "" } as const } };
    expect(apresVersion(plusieurs, ici)).toBe(`Version de ${heure}, par plusieurs agents`);
    expect(apresVersion({ ...r, cote: "avant" }, ici)).toBe(`Avant sa suppression à ${heure}, par Assistant`);
  });
});

describe("ce que montrait la carte", () => {
  beforeEach(() => localStorage.clear());
  it("se retrouve en revenant, pour le même fichier seulement", () => {
    expect(vueFichierGardee("p", "c", "a.pdf")).toEqual({});
    garderVueFichier("p", "c", "a.pdf", { page: 3, zoom: "largeur" });
    garderVueFichier("p", "c", "a.pdf", { mode: "source" });
    expect(vueFichierGardee("p", "c", "a.pdf")).toEqual({ page: 3, zoom: "largeur", mode: "source" });
    expect(vueFichierGardee("p", "c", "b.pdf")).toEqual({});
    expect(vueFichierGardee("p", "d", "a.pdf")).toEqual({});
    garderVueFichier("p", "c", "b.pdf", { page: 1 });
    expect(vueFichierGardee("p", "c", "a.pdf")).toEqual({});
  });
  it("un stockage illisible ou plein ne gêne pas", () => {
    localStorage.setItem("binome.fichier.p.c", "{");
    expect(vueFichierGardee("p", "c", "a.pdf")).toEqual({});
    localStorage.setItem("binome.fichier.p.c", "null");
    expect(vueFichierGardee("p", "c", "a.pdf")).toEqual({});
    const poser = Storage.prototype.setItem;
    Storage.prototype.setItem = () => {
      throw new Error("plein");
    };
    expect(() => garderVueFichier("p", "c", "a.pdf", { page: 1 })).not.toThrow();
    Storage.prototype.setItem = poser;
  });
});

describe("les cas limites", () => {
  it("un chemin se nettoie en tête seulement", () => {
    expect(cheminFichier(carte("././a.md"))).toBe("a.md");
    expect(cheminFichier(carte("docs/./a.md"))).toBe("docs/./a.md");
  });
  it("une page HTML dit ce qu'elle est, un modèle où il s'ouvre", () => {
    expect(modesDe("html")[0]).toEqual({ id: "rendu", libelle: "Page", titre: "La page, isolée et sans réseau" });
    expect(modeleFichier({ modele: "vue-2d" })?.ici).toBe("dans Vue 2D");
    expect(modeleFichier({ modele: "electronique" })?.ici).toBe("dans Électronique");
  });
  it("une page négative n'existe pas", () => {
    expect(montrerIci(evenement({ chemin: "a", page: -1 }), "f", "a")).toEqual({});
  });
  it("un instant tient toute sa place", () => {
    expect(lireInstant("12:05:05")).toBe(43_505);
    expect(lireInstant("x1:24")).toBeNull();
  });
  it("un lien ne se juge que par son début", () => {
    expect(lienDe("a.md", "http://a.fr")).toEqual({ adresse: "http://a.fr" });
    expect(lienDe("a.md", "x/https://y")).toStrictEqual({ chemin: "x/https:/y" });
    expect(lienDe("a.md", "x/a:b")).toStrictEqual({ chemin: "x/a:b" });
    expect(lienDe("docs/dossiers/x/a.md", "b.md")).toStrictEqual({ chemin: "docs/dossiers/x/b.md" });
  });
  it("une version d'un autre fichier n'est pas là ; une vieille suppression dit son jour", () => {
    const version = (chemin: string): Version => ({
      id: 1,
      quand: "2020-03-02T10:00:00Z",
      auteur: { sorte: "humain", id: "h", nom: "Humain" },
      message: null,
      titre: "",
      fichiers: [{ chemin, genre: "supprime", plus: 0, moins: 1, garde: true }],
    });
    expect(rangees([version("autre.md")], "a.md", true)).toEqual([]);
    const [r] = rangees([version("a.md")], "a.md", true);
    expect(apresVersion(r)).toMatch(/^Avant sa suppression le 2 mars 2020, \d\d:\d\d, par toi$/);
  });
});

describe("dire une version", () => {
  afterEach(() => choisirLangue("fr", {}));
  const quand = new Date(2020, 2, 2, 14, 32);
  const lendemain = new Date(2020, 2, 3).getTime();
  const rang = (p: object, auteur: object = { sorte: "agent", id: "a", nom: "Ada" }) =>
    ({ cote: "apres", origine: false, version: { quand: quand.toISOString(), auteur }, ...p }) as unknown as Parameters<typeof apresVersion>[0];

  it("dit de qui elle est", () => {
    const par = (auteur: object) => apresVersion(rang({}, auteur), quand.getTime());
    expect(par({ sorte: "agent", id: "a", nom: "Ada" })).toBe("Version de 14:32, par Ada");
    expect(par({ sorte: "agent", id: null, nom: "" })).toBe("Version de 14:32, par plusieurs agents");
    expect(par({ sorte: "dehors", id: null, nom: "" })).toBe("Version de 14:32, hors de Binome");
    expect(par({ sorte: "humain", id: null, nom: "Zoé" })).toBe("Version de 14:32, par Zoé");
    expect(par({ sorte: "humain", id: null, nom: "" })).toBe("Version de 14:32, par toi");
    // Un agent qui s'appelle « Toi » n'est pas l'humain.
    expect(par({ sorte: "agent", id: "t", nom: "Toi" })).toBe("Version de 14:32, par Toi");
  });

  it("dit son heure, et son jour s'il est passé", () => {
    expect(apresVersion(rang({}), lendemain)).toBe("Version du 2 mars 2020, 14:32, par Ada");
    expect(apresVersion(rang({ cote: "avant" }), quand.getTime())).toBe("Avant sa suppression à 14:32, par Ada");
  });

  it("dit qu'elle est remise, sans son auteur", () => {
    expect(versionRemise(rang({ origine: true }))).toBe("L'état d'avant le premier changement remis.");
    expect(versionRemise(rang({}), quand.getTime())).toBe("Version de 14:32 remis.");
    expect(versionRemise(rang({}), lendemain)).toBe("Version du 2 mars 2020 remis.");
    expect(versionRemise(rang({ cote: "avant" }), quand.getTime())).toBe("Avant sa suppression à 14:32 remis.");
    expect(versionRemise(rang({ cote: "avant" }), lendemain)).toBe("Avant sa suppression le 2 mars 2020 remis.");
  });

  it("le titre d'origine se reconnaît dans les deux langues", () => {
    choisirLangue("en", { Fichier: "File" });
    expect(titreFichier("File", null, "docs/plan.pdf")).toBe("plan.pdf");
    expect(titreFichier("Fichier", null, "docs/plan.pdf")).toBe("plan.pdf");
    expect(titreFichier("Mon plan", null, "docs/plan.pdf")).toBeNull();
  });
});
