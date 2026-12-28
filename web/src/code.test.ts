// @vitest-environment node
import { describe, expect, it } from "vitest";

import {
  type Changement,
  type Entree,
  type EtatGit,
  type EvenementCode,
  type Version,
  GENRES,
  aSuivre,
  allerArbre,
  arbre,
  auteurDe,
  bilan,
  bilanCommit,
  carteCode,
  cheminSaisi,
  citation,
  citer,
  compteLignes,
  concerne,
  couper,
  decouperTitre,
  depuisEditeur,
  destinataire,
  dossierDe,
  dossiersVers,
  empreinteBloc,
  extrait,
  estCode,
  fichierDemande,
  fichierOuvert,
  joindre,
  langueDe,
  lireCitation,
  nomDe,
  parJour,
  bilanRecuperer,
  demandeFusion,
  diverge,
  identiteDe,
  PROJET_CHANGE,
  PROJET_REGLE,
  pousserPossible,
  recuperable,
  recentes,
  situation,
  taille,
  trier,
  versEditeur,
} from "./code";

const entree = (nom: string, dossier = false): Entree => ({ nom, chemin: nom, dossier, ecriture: true, taille: 1, sorte: dossier ? null : "texte" });
const change = (chemin: string, plus = 1, moins = 0): Changement => ({ chemin, genre: "modifie", plus, moins, garde: true });
const git = (g: Partial<EtatGit> = {}): EtatGit => ({
  etat: "pret",
  raison: null,
  branche: "main",
  branches: ["main"],
  distant: { nom: "origin", adresse: "https://exemple.fr/a.git" },
  suivie: "origin/main",
  avance: 0,
  retard: 0,
  fichiers: [],
  commits: [],
  identite: { nom: "Ada", email: "ada@exemple.fr" },
  ...g,
});

describe("la carte Code", () => {
  it("se reconnaît à son manifeste", () => {
    expect(estCode({ manifeste: { code: true } })).toBe(true);
    for (const manifeste of [{ code: "oui" }, {}, null, undefined]) expect(estCode({ manifeste })).toBe(false);
  });

  it("un fichier s'ouvre dans celle du canevas affiché, sinon dans une autre", () => {
    const m = { code: true };
    const elements = {
      n: { canvas: "root", manifeste: {} },
      a: { canvas: "autre", manifeste: m },
      b: { canvas: "root", manifeste: m },
      c: { canvas: "root", manifeste: m },
    };
    expect(carteCode(elements, "root")).toBe("b");
    expect(carteCode(elements, "autre")).toBe("a");
    expect(carteCode(elements, "vide")).toBe("a");
    expect(carteCode({ n: elements.n }, "root")).toBeNull();
  });
});

describe("chemins", () => {
  it("nom et dossier", () => {
    expect([nomDe("src/a/b.rs"), dossierDe("src/a/b.rs")]).toEqual(["b.rs", "src/a"]);
    expect([nomDe("b.rs"), dossierDe("b.rs")]).toEqual(["b.rs", ""]);
    expect([nomDe("/dossiers/Docs/b.md"), dossierDe("/dossiers/Docs/b.md")]).toEqual(["b.md", "/dossiers/Docs"]);
  });

  it("les dossiers à déplier pour voir un fichier", () => {
    expect(dossiersVers("src/a/b.rs")).toEqual(["src", "src/a"]);
    expect(dossiersVers("b.rs")).toEqual([]);
    // Un dossier supplémentaire est à la racine, d'un bloc.
    expect(dossiersVers("/dossiers/Docs/x/b.md")).toEqual(["/dossiers/Docs", "/dossiers/Docs/x"]);
  });

  it("un nom dans un dossier", () => {
    expect(joindre("src", "a.rs")).toBe("src/a.rs");
    expect(joindre("", "a.rs")).toBe("a.rs");
  });

  it("ce que l'humain tape devient un chemin, ou dit pourquoi non", () => {
    expect(cheminSaisi("  ./src//a.rs ")).toEqual({ chemin: "src/a.rs" });
    expect(cheminSaisi("/dossiers/Docs/a.md")).toEqual({ chemin: "/dossiers/Docs/a.md" });
    expect(cheminSaisi("notes/mon idée.md")).toEqual({ chemin: "notes/mon idée.md" });
    expect(cheminSaisi(" ")).toEqual({ erreur: "Donne un nom au fichier." });
    expect(cheminSaisi("./")).toEqual({ erreur: "Donne un nom au fichier." });
    expect(cheminSaisi("src/")).toEqual({ erreur: "Il manque le nom du fichier après « src/ »." });
    expect(cheminSaisi("a/../b")).toEqual({ erreur: "« .. » ne marche pas ici : écris le chemin depuis le dossier du projet." });
    expect(cheminSaisi("/etc/passwd")).toEqual({ erreur: "Le chemin part du dossier du projet, ou de /dossiers/<nom>." });
    expect(cheminSaisi("/dossiers/Docs")).toEqual({ erreur: "Le chemin part du dossier du projet, ou de /dossiers/<nom>." });
  });

  it("dossiers d'abord, puis l'ordre alphabétique, nombres compris", () => {
    const l = [entree("b10.md"), entree("src", true), entree("B2.md"), entree("éa.md"), entree("docs", true), entree("a.md")];
    expect(trier(l).map((e) => e.nom)).toEqual(["docs", "src", "a.md", "B2.md", "b10.md", "éa.md"]);
    // La liste reçue n'est pas changée.
    expect(l[0].nom).toBe("b10.md");
  });

  it("coupe un long chemin au milieu, jamais dans le nom", () => {
    expect(couper("src/a.rs", 20)).toBe("src/a.rs");
    expect(couper("crates/binome-server/src/code/a.rs", 20)).toBe("crates/…/code/a.rs");
    expect(couper("un/deux/trois/quatre/cinq.rs", 12)).toBe("…/cinq.rs");
    expect(couper("un-nom-de-fichier-vraiment-long.rs", 10)).toBe("un-nom-de-fichier-vraiment-long.rs");
  });
});

describe("langages", () => {
  it.each([
    ["a.rs", "rust"],
    ["a.PY", "python"],
    ["a.pyi", "python"],
    ["README.md", "markdown"],
    ["a.markdown", "markdown"],
    ["a.ts", "ts"],
    ["a.mts", "ts"],
    ["a.tsx", "tsx"],
    ["a.js", "js"],
    ["a.mjs", "js"],
    ["a.cjs", "js"],
    ["a.jsx", "jsx"],
    ["a.json", "json"],
    ["a.webmanifest", "json"],
    ["a.css", "css"],
    ["a.html", "html"],
    ["a.htm", "html"],
    ["a.svg", "html"],
    ["a.xml", "html"],
    ["a.vue", "html"],
    ["Makefile", null],
    ["a.toml", null],
    ["rs", null],
    [".json", null],
  ])("%s", (chemin, langue) => expect(langueDe(`dossier.rs/${chemin}`)).toBe(langue));
});

describe("citer des lignes", () => {
  const texte = "un\ndeux\ntrois\nquatre\n";

  it("nomme les lignes, une ou plusieurs", () => {
    expect(citation("src/a.rs", 10, 24)).toBe("src/a.rs:L10-24");
    expect(citation("src/a.rs", 3, 3)).toBe("src/a.rs:L3");
  });

  it("et les retrouve", () => {
    expect(lireCitation("src/a.rs:L10-24")).toEqual({ chemin: "src/a.rs", de: 10, a: 24 });
    expect(lireCitation("/dossiers/D/a b.rs:L3")).toEqual({ chemin: "/dossiers/D/a b.rs", de: 3, a: 3 });
    expect(lireCitation("src/a.rs")).toBeNull();
    expect(lireCitation(":L3")).toBeNull();
    expect(lireCitation("a:L3x")).toBeNull();
  });

  it("joint le passage au message", () => {
    expect(citer("a.txt", texte, 2, 3)).toEqual({ id: "a.txt:L2-3", kind: "code", title: "a.txt:L2-3", text: "deux\ntrois" });
    expect(citer("a.txt", texte, 1, 1).text).toBe("un");
  });

  it("coupe un passage trop long, et le dit", () => {
    const long = citer("a.txt", "x".repeat(5000), 1, 1).text;
    expect(long).toBe(`${"x".repeat(4000)}\n… (passage coupé)`);
    expect(citer("a.txt", "x".repeat(4000), 1, 1).text).toHaveLength(4000);
  });

  it("dit combien de lignes sont choisies", () => {
    expect(compteLignes(4, 4)).toBe("Ligne 4");
    expect(compteLignes(4, 6)).toBe("Lignes 4 à 6");
  });
});

describe("auteurs et versions", () => {
  const agent = { sorte: "agent", id: "a1", nom: "Assistant" } as const;
  const version = (id: number, quand: string, fichiers = [change("a")]): Version => ({ id, quand, auteur: agent, message: null, titre: "", fichiers });

  it("nomme l'auteur vu de l'humain", () => {
    expect(auteurDe(agent)).toBe("Assistant");
    const humain = (nom: string) => auteurDe({ sorte: "humain", id: null, nom }, "Léa");
    expect(["Léa", "Humain", ""].map(humain)).toEqual(["Toi", "Toi", "Toi"]);
    // Quelqu'un d'autre sur le même projet.
    expect(humain("Ada")).toBe("Ada");
    expect(auteurDe({ sorte: "dehors", id: null, nom: "" })).toBe("Hors de Binome");
    expect(auteurDe({ sorte: "agent", id: null, nom: "" })).toBe("Plusieurs agents");
  });

  it("résume une version", () => {
    expect(bilan([change("a", 40, 10), change("b", 0, 2)])).toEqual({ fichiers: "2 fichiers", plus: 40, moins: 12 });
    expect(bilan([change("src/a.rs", 1, 0)])).toEqual({ fichiers: "a.rs", plus: 1, moins: 0 });
  });

  it("range les versions par jour", () => {
    const maintenant = new Date(2026, 11, 25, 9).getTime();
    const le = (j: number, h: number, mois = 11, an = 2026) => new Date(an, mois, j, h).toISOString();
    const l = [version(6, le(25, 8)), version(5, le(25, 0)), version(4, le(24, 23)), version(3, le(20, 1)), version(2, le(20, 0)), version(1, le(31, 0, 11, 2025))];
    expect(parJour(l, maintenant).map((g) => [g.jour, g.versions.map((v) => v.id)])).toEqual([
      ["Aujourd'hui", [6, 5]],
      ["Hier", [4]],
      ["20 décembre", [3, 2]],
      ["31 décembre 2025", [1]],
    ]);
  });

  it("réunit une page plus ancienne et les nouvelles sans doublon", () => {
    const v = (id: number, titre = "") => ({ ...version(id, ""), titre });
    expect(recentes([v(9), v(8, "neuve")], [v(8, "vieille"), v(7)]).map((x) => [x.id, x.titre])).toEqual([[9, ""], [8, "neuve"], [7, ""]]);
  });

  it("un trou entre les deux : les anciennes se relisent", () => {
    // Rien en commun, il peut en manquer entre les deux.
    const v = (id: number) => version(id, "");
    expect(recentes([v(9), v(8)], [v(5), v(4)]).map((x) => x.id)).toEqual([9, 8]);
    expect(recentes([], [v(5)])).toEqual([]);
    expect(recentes([v(1)], []).map((x) => x.id)).toEqual([1]);
  });

  it("chaque genre de changement a un mot", () => {
    expect(Object.values(GENRES).map((g) => g.lettre).join("")).toBe("AMSRC");
    expect(GENRES.cree.mot).toBe("créé");
  });

  it("à qui parler d'un fichier : le dernier agent qui l'a changé, sinon l'agent par défaut", () => {
    const agents = [{ id: "a0", name: "Un" }, { id: "a1", name: "Assistant" }];
    expect(destinataire(agent, agents)).toBe("a1");
    expect(destinataire({ ...agent, id: "parti" }, agents)).toBe("a0");
    expect(destinataire({ sorte: "humain", id: "a1", nom: "" }, agents)).toBe("a0");
    expect(destinataire(null, agents)).toBe("a0");
    expect(destinataire(null, [])).toBe("");
  });
});

describe("suivre l'agent", () => {
  const e = (fichiers: string[] | null): EvenementCode => ({ type: "code", fichiers, versions: false, git: false, propositions: false });

  it("un événement concerne un fichier, ou tous", () => {
    expect(concerne(e(["a", "b"]), "a")).toBe(true);
    expect(concerne(e(["a"]), "b")).toBe(false);
    expect(concerne(e(null), "b")).toBe(true);
  });

  it("ouvre le dernier fichier changé, sauf ceux que l'humain vient d'enregistrer", () => {
    expect(aSuivre(e(["a", "b"]), () => false)).toBe("b");
    expect(aSuivre(e(["a", "b"]), (c) => c === "b")).toBe("a");
    expect(aSuivre(e(["b"]), () => true)).toBeNull();
    expect(aSuivre(e([]), () => false)).toBeNull();
    // « Beaucoup de fichiers » : aucun ne se distingue.
    expect(aSuivre(e(null), () => false)).toBeNull();
  });
});

describe("projet/fichier, le sujet commun", () => {
  const m = (donnees: unknown, plus: object = {}, cartes = ["c", "x"]) => ({
    evenement: { sujet: "projet/fichier", horodatage: 1, donnees, de: { id: "x", nom: "X" }, ...plus },
    cartes,
  });

  it("montre le fichier demandé, à ses lignes", () => {
    expect(fichierDemande(m({ chemin: "src/a.rs" }), "c")).toEqual({ chemin: "src/a.rs" });
    expect(fichierDemande(m({ chemin: "./a", ligne: 3 }), "c")).toEqual({ chemin: "a", lignes: { de: 3, a: 3 } });
    expect(fichierDemande(m({ chemin: "/projet/b/./c", ligne: 1, fin: 24 }), "c")).toEqual({ chemin: "b/./c", lignes: { de: 1, a: 24 } });
    expect(fichierDemande(m({ chemin: "/dossiers/Docs/a", ligne: 5, fin: 2 }), "c")?.lignes).toEqual({ de: 5, a: 5 });
    for (const ligne of [0, -1, 1.5, "3", null]) expect(fichierDemande(m({ chemin: "a", ligne }), "c")).toEqual({ chemin: "a" });
  });

  it("laisse ce qui n'est pas pour elle", () => {
    const d = { chemin: "a" };
    expect(fichierDemande(m(d, { sujet: "projet/autre" }), "c")).toBeNull();
    expect(fichierDemande(m(d, { appel: true }), "c")).toBeNull();
    expect(fichierDemande(m(d, {}, ["x"]), "c")).toBeNull();
    // Sa propre annonce ne lui revient pas.
    expect(fichierDemande(m(d), "x")).toBeNull();
    for (const rien of [null, {}, { chemin: 3 }, { chemin: "" }, { chemin: "./" }]) expect(fichierDemande(m(rien), "c")).toBeNull();
  });

  it("dit ce que l'humain ouvre", () => {
    expect(fichierOuvert("a")).toEqual({ chemin: "a" });
    expect(fichierOuvert("a", { de: 2, a: 4 })).toEqual({ chemin: "a", ligne: 2, fin: 4 });
  });
});

describe("fins de ligne", () => {
  it("l'éditeur n'en voit qu'une sorte", () => {
    expect(versEditeur("a\r\nb\n")).toBe("a\nb\n");
  });

  it("le fichier retrouve les siennes, même mêlées", () => {
    expect(depuisEditeur("a\nX\nc\n", "a\r\nb\r\nc\r\n")).toBe("a\r\nX\r\nc\r\n");
    expect(depuisEditeur("a\nX\nb\nc\n", "a\r\nb\nc\r\n")).toBe("a\r\nX\r\nb\nc\r\n");
    expect(depuisEditeur("a\nX\nb\nc\n", "a\r\nb\nc\n")).toBe("a\r\nX\nb\nc\n");
    expect(depuisEditeur("a\nb", "a\nb\nc")).toBe("a\nb");
  });

  it("une dernière ligne sans retour n'en reçoit pas", () => {
    expect(depuisEditeur("a\nb\nc", "a\r\nb")).toBe("a\r\nb\r\nc");
    expect(depuisEditeur("a", "a\r\nb")).toBe("a");
    expect(depuisEditeur("", "a\r\n")).toBe("");
  });
});

describe("le fil", () => {
  it("les fichiers cités par un outil sont des liens dans son titre", () => {
    expect(decouperTitre("Modifier src/a.rs", ["src/a.rs"])).toEqual({ morceaux: [{ texte: "Modifier " }, { texte: "src/a.rs", fichier: "src/a.rs" }], autres: [] });
    expect(decouperTitre("Écrire", ["src/a.rs", "b.md"])).toEqual({ morceaux: [{ texte: "Écrire" }], autres: ["src/a.rs", "b.md"] });
    expect(decouperTitre("Lire b.md et a.rs, vite", ["a.rs", "b.md", "c"])).toEqual({
      morceaux: [{ texte: "Lire " }, { texte: "b.md", fichier: "b.md" }, { texte: " et " }, { texte: "a.rs", fichier: "a.rs" }, { texte: ", vite" }],
      autres: ["c"],
    });
  });

  it("un nom ne se reconnaît pas au milieu d'un autre", () => {
    expect(decouperTitre("Lire data.rs", ["a.rs"])).toEqual({ morceaux: [{ texte: "Lire data.rs" }], autres: ["a.rs"] });
    expect(decouperTitre("Lire a.rst", ["a.rs"])).toEqual({ morceaux: [{ texte: "Lire a.rst" }], autres: ["a.rs"] });
    // Le plus long l'emporte ; un chemin absolu contient le chemin du projet.
    expect(decouperTitre("Lire /travail/src/a.rs", ["a.rs", "src/a.rs"])).toEqual({
      morceaux: [{ texte: "Lire /travail/" }, { texte: "src/a.rs", fichier: "src/a.rs" }],
      autres: ["a.rs"],
    });
  });

  it("sans fichier, le titre reste entier", () => {
    expect(decouperTitre("Chercher", undefined)).toEqual({ morceaux: [{ texte: "Chercher" }], autres: [] });
  });
});

describe("Git en mots", () => {
  it("dit où en est la branche", () => {
    expect(situation(git())).toBe("À jour avec origin");
    expect(situation(git({ avance: 1 }))).toBe("1 commit à pousser");
    expect(situation(git({ avance: 2, retard: 1 }))).toBe("2 commits à pousser · 1 commit à récupérer");
    expect(situation(git({ retard: 3 }))).toBe("3 commits à récupérer");
    expect(situation(git({ distant: null }))).toBe("Pas d'adresse où pousser");
  });

  it("propose de pousser quand il y a de quoi", () => {
    const commit = { id: "a", titre: "", auteur: "", quand: "", pousse: false };
    expect(pousserPossible(git())).toBe(false);
    expect(pousserPossible(git({ avance: 1 }))).toBe(true);
    // Sans adresse, elle se demande à ce moment-là.
    expect(pousserPossible(git({ distant: null, commits: [commit] }))).toBe(true);
    expect(pousserPossible(git({ distant: null }))).toBe(false);
    expect(pousserPossible(git({ avance: 1, branche: null }))).toBe(false);
  });

  it("récupère quand le distant se lit, et confie une fusion", () => {
    const commits = [{ id: "a", titre: "", auteur: "", quand: "", pousse: true }];
    expect(recuperable(git({ commits }))).toBe(true);
    expect(recuperable(git())).toBe(false);
    expect(recuperable(git({ commits, distant: null }))).toBe(false);
    expect(recuperable(git({ commits, branche: null }))).toBe(false);
    expect([diverge(git({ avance: 1, retard: 1 })), diverge(git({ avance: 1 })), diverge(git({ retard: 1 }))]).toEqual([true, false, false]);
    expect([bilanRecuperer(0), bilanRecuperer(1), bilanRecuperer(2)]).toEqual([
      "Rien de neuf à récupérer.",
      "1 commit récupéré.",
      "2 commits récupérés.",
    ]);
    const demande = demandeFusion("Ada", git({ avance: 1, retard: 2 }));
    expect(demande).toMatch(/^@Ada Fusionne « origin\/main » dans « main » : les deux ont avancé \(1 commit ici, 2 commits là-bas\)\. Le distant/);
    expect(demande).toContain("Garde le travail des deux côtés");
    expect(demande).toMatch(/Ne pousse pas\.$/);
  });

  it("annonce les réglages changés sous deux noms distincts", () => {
    expect([PROJET_CHANGE, PROJET_REGLE]).toEqual(["binome:projet", "binome:projet-regle"]);
  });

  it("n'accepte un auteur que complet", () => {
    expect(identiteDe(" ", "")).toBeNull();
    expect(identiteDe("Ada", "")).toBeUndefined();
    expect(identiteDe("", "a@b")).toBeUndefined();
    expect(identiteDe("Ada", "a")).toBeUndefined();
    expect(identiteDe(" Ada ", " a@b ")).toEqual({ name: "Ada", email: "a@b" });
  });

  it("dit ce qui manque pour commiter", () => {
    const f = { chemin: "a", genre: "modifie", de: null } as const;
    const id = { nom: "Ada", email: "ada@exemple.fr" };
    expect(bilanCommit([f], ["a"], "Message", id)).toBeNull();
    expect(bilanCommit([f], [], "Message", id)).toBe("Choisis au moins un fichier.");
    expect(bilanCommit([f], ["parti"], "Message", id)).toBe("Choisis au moins un fichier.");
    expect(bilanCommit([f], ["a"], "  ", id)).toBe("Écris un message.");
    expect(bilanCommit([f], ["a"], "m", { nom: " ", email: "a@b" })).toBe("Donne ton nom et ton adresse : ils signent le commit.");
    expect(bilanCommit([f], ["a"], "m", { nom: "Ada", email: "ada" })).toBe("Donne ton nom et ton adresse : ils signent le commit.");
    expect(bilanCommit([{ ...f, genre: "conflit" }], ["a"], "m", id)).toBe("Règle d'abord le conflit de « a ».");
  });
});

it("une taille en mots", () => {
  expect([taille(12), taille(1536), taille(1024), taille(3_355_443), taille(20 * 1024 * 1024)]).toEqual(["12 o", "1,5 Kio", "1 Kio", "3,2 Mio", "20 Mio"]);
});

it("un bloc garde son empreinte tant que son contenu ne change pas", () => {
  const e = empreinteBloc("v3", "a.rs", ["x"], ["y"]);
  expect(empreinteBloc("v3", "a.rs", ["x"], ["y"])).toBe(e);
  const autres = [
    empreinteBloc("v4", "a.rs", ["x"], ["y"]),
    empreinteBloc("v3", "b.rs", ["x"], ["y"]),
    empreinteBloc("v3", "a.rs", ["z"], ["y"]),
    empreinteBloc("v3", "a.rs", ["x"], ["z"]),
    empreinteBloc("v3", "a.rs", ["x", "y"], []),
    empreinteBloc("v3", "a.rs", ["y"], ["x"]),
  ];
  expect(new Set([e, ...autres]).size).toBe(7);
  expect(e).toMatch(/^[0-9a-z]+$/);
});

describe("l'arbre des fichiers", () => {
  const e = (chemin: string, dossier = false): Entree => ({ ...entree(nomDe(chemin), dossier), chemin });
  const contenus = {
    "": [e("a.md"), e("src", true), e("web", true)],
    src: [e("src/b.rs"), e("src/x", true)],
    "src/x": [e("src/x/c.rs")],
  };
  const l = arbre(contenus, new Set(["src", "src/x", "web"]));

  it("montre ce qui est déplié, dossiers d'abord", () => {
    expect(l.map((r) => [r.entree.chemin, r.niveau, r.ouvert])).toEqual([
      ["src", 1, true],
      ["src/x", 2, true],
      ["src/x/c.rs", 3, false],
      ["src/b.rs", 2, false],
      // Déplié, mais pas encore lu.
      ["web", 1, true],
      ["a.md", 1, false],
    ]);
    expect(arbre(contenus, new Set(["src/x"])).map((r) => r.entree.chemin)).toEqual(["src", "web", "a.md"]);
    expect(arbre({}, new Set())).toEqual([]);
  });

  it.each([
    ["src", "ArrowDown", { aller: "src/x" }],
    ["a.md", "ArrowDown", null],
    ["src", "ArrowUp", null],
    ["src/x", "ArrowUp", { aller: "src" }],
    ["web", "Home", { aller: "src" }],
    ["src", "End", { aller: "a.md" }],
    ["src", "ArrowRight", { aller: "src/x" }],
    ["web", "ArrowRight", null],
    ["a.md", "ArrowRight", null],
    ["src/b.rs", "ArrowRight", null],
    ["src", "ArrowLeft", { basculer: "src" }],
    ["src/b.rs", "ArrowLeft", { aller: "src" }],
    ["src/x/c.rs", "ArrowLeft", { aller: "src/x" }],
    ["a.md", "ArrowLeft", null],
    ["a.md", "x", null],
    ["parti", "ArrowDown", { aller: "src" }],
  ])("%s, %s", (chemin, touche, attendu) => expect(allerArbre(l, chemin, touche)).toEqual(attendu));

  it("un dossier replié se déplie vers la droite, et reste replié vers la gauche", () => {
    const replie = arbre(contenus, new Set(["src"]));
    expect(allerArbre(replie, "src/x", "ArrowRight")).toEqual({ basculer: "src/x" });
    expect(allerArbre(replie, "src/x", "ArrowLeft")).toEqual({ aller: "src" });
    expect(allerArbre(replie, "web", "ArrowLeft")).toBeNull();
  });
});

describe("une ligne trouvée", () => {
  it("marque le mot cherché", () => {
    expect(extrait("  let Total = total;", "total", false)).toEqual(["let ", "Total", " = ", "total", ";"]);
    expect(extrait("  let Total = total;", "total", true)).toEqual(["let Total = ", "total", ";"]);
    expect(extrait("total", "total", true)).toEqual(["", "total", ""]);
    // Le moteur a trouvé autrement (accents) : la ligne se montre telle quelle.
    expect(extrait("été", "ete", false)).toEqual(["été"]);
    expect(extrait("a.b", ".", false)).toEqual(["a", ".", "b"]);
  });

  it("coupe ce qui la précède de trop loin", () => {
    expect(extrait(`${"x".repeat(80)} mot suite`, "mot", false)).toEqual([`…${"x".repeat(23)} `, "mot", " suite"]);
    expect(extrait(`${"x".repeat(40)}mot`, "mot", false)[0]).toBe("x".repeat(40));
    expect(extrait(`${"x".repeat(41)}mot`, "mot", false)[0]).toBe(`…${"x".repeat(24)}`);
  });
});

describe("aux bords", () => {
  it("chemins et tailles", () => {
    expect(cheminSaisi("/etc/a/b")).toEqual({ erreur: "Le chemin part du dossier du projet, ou de /dossiers/<nom>." });
    expect(couper("src/a.rs", 8)).toBe("src/a.rs");
    expect(couper("crates/binome-server/src/code/a.rs", 18)).toBe("crates/…/code/a.rs");
    expect([taille(1024 ** 2), taille(1100)]).toEqual(["1 Mio", "1,1 Kio"]);
    expect(lireCitation("autre\na.rs:L3")).toBeNull();
    expect(Object.values(GENRES).map((g) => g.mot)).toEqual(["créé", "modifié", "supprimé", "renommé", "en conflit"]);
  });

  it("les fichiers cités par un titre", () => {
    const f = (texte: string) => ({ texte, fichier: texte });
    expect(decouperTitre("a.rs", ["a.rs"]).morceaux).toEqual([f("a.rs")]);
    expect(decouperTitre("a.rs b.md", ["a.rs", "b.md"]).morceaux).toEqual([f("a.rs"), { texte: " " }, f("b.md")]);
    // Le plus long d'abord : le bon fichier s'ouvre.
    expect(decouperTitre("Lire a.rs.bak", ["a.rs", "a.rs.bak"]).morceaux[1]).toEqual(f("a.rs.bak"));
  });

  it("autant de fins de ligne des deux sortes : une nouvelle ligne prend la longue", () => {
    expect(depuisEditeur("a\nx\nb\nc", "a\r\nb\nc")).toBe("a\r\nx\r\nb\nc");
  });

  it("une page relue ne répète rien", () => {
    const v = (id: number) => ({ id }) as Version;
    expect(recentes([v(9), v(8), v(7)], [v(9), v(8), v(7), v(6)]).map((x) => x.id)).toEqual([9, 8, 7, 6]);
  });

  it("l'arbre : une ligne inconnue, un dossier ouvert encore vide", () => {
    const l = arbre({ "": [entree("d", true)] }, new Set(["d"]));
    expect(allerArbre(l, "inconnu", "ArrowRight")).toBeNull();
    expect(allerArbre(l, "inconnu", "ArrowLeft")).toBeNull();
    expect(allerArbre(l, "d", "ArrowRight")).toBeNull();
  });

  it("une longue ligne trouvée par son fichier reste entière", () => {
    expect(extrait("x".repeat(60), "q", false)).toEqual(["x".repeat(60)]);
  });
});
