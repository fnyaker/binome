// @vitest-environment node
import { afterEach, describe, expect, it } from "vitest";

import { choisirLangue } from "../langues/langue";
import type { ProjectJSON } from "../schema";
import {
  APPORTE,
  BORNES_FLUX,
  type Declencheur,
  FAMILLES,
  MORCEAUX,
  paramsDuMorceau,
  type Flux,
  JOURS,
  LANGAGES,
  ajouterRecette,
  autresRecettes,
  type Noeud,
  SORTES,
  type Sorte,
  TESTS,
  attend,
  avant,
  confier,
  declencheursDe,
  direDeclencheur,
  direJours,
  estDesFlux,
  exemple,
  entreeDe,
  estCarteFlux,
  estDuCode,
  fluxDe,
  fluxNeuf,
  identifiant,
  libelleSortie,
  listerFlux,
  nomLibre,
  nu,
  paramsNeufs,
  questionDe,
  renommerCitations,
  sansAgent,
  resumeEtape,
  sorties,
  sources,
  testsDe,
  valeurs,
} from "./modele";

const n = (id: string, sorte: Sorte, params: Record<string, unknown> = {}, nom = id): Noeud => ({ id, sorte, nom, x: 0, y: 0, params });
const l = (de: string, vers: string, sortie = "sortie") => ({ id: `${de}-${vers}`, de, sortie, vers });
const f = (noeuds: Noeud[], liens: Flux["liens"] = []): Flux => ({ nom: "F", description: "", noeuds, liens });
const titre = (id: string) => `Note ${id}`;

describe("lire les flux du document", () => {
  const projet = {
    flux: {
      b: {
        nom: "Écrire",
        description: "d",
        actif: false,
        auteur: "a1",
        auteurNom: "Assistant",
        aValider: true,
        noeuds: {
          deux: { sorte: "agent", nom: "Deux", x: 9, y: 0, params: { agent: "A" } },
          un: { sorte: "depart", nom: "Un", x: 1, y: 5 },
          haut: { sorte: "script", nom: "Haut", x: 1, y: 2 },
          futur: { sorte: "teleporter", nom: "?", x: 0, y: 0 },
          nu: { sorte: "reunir" },
        },
        liens: {
          bon: { de: "un", sortie: "sortie", vers: "deux" },
          court: { de: "un", vers: "haut" },
          sansDepart: { de: "parti", sortie: "sortie", vers: "deux" },
          sansFin: { de: "un", sortie: "sortie", vers: "futur" },
        },
      },
      a: { nom: "avis" },
      c: {},
    },
  } as unknown as ProjectJSON;

  it("range les étapes de gauche à droite et oublie ce qui ne tient pas", () => {
    const x = fluxDe(projet, "b")!;
    expect(x.noeuds.map((e) => e.id)).toEqual(["nu", "haut", "un", "deux"]);
    expect(x.noeuds[0]).toEqual({ id: "nu", sorte: "reunir", nom: "", x: 0, y: 0, params: {} });
    expect(x.noeuds[3].params).toEqual({ agent: "A" });
    expect(x.liens).toEqual([
      { id: "bon", de: "un", sortie: "sortie", vers: "deux" },
      { id: "court", de: "un", sortie: "sortie", vers: "haut" },
    ]);
    expect({ ...x, noeuds: 0, liens: 0 }).toEqual({
      id: "b", nom: "Écrire", description: "d", noeuds: 0, liens: 0, actif: false, auteur: "a1", auteurNom: "Assistant", aValider: true,
    });
    expect(nu(x)).toEqual({ nom: "Écrire", description: "d", noeuds: x.noeuds, liens: x.liens });
    expect(fluxDe(projet, "z")).toBeNull();
    expect(fluxDe({}, "z")).toBeNull();
  });

  it("les liste par nom, avec des défauts sûrs", () => {
    expect(listerFlux(projet).map((x) => x.id)).toEqual(["c", "a", "b"]);
    expect(listerFlux(projet)[0]).toEqual({
      id: "c", nom: "", description: "", noeuds: [], liens: [], actif: true, auteur: "", auteurNom: "", aValider: false,
    });
    expect(listerFlux({ flux: { y: { nom: "x" }, b: { nom: "x" } } }).map((x) => x.id)).toEqual(["b", "y"]);
    expect(listerFlux({})).toEqual([]);
  });

  it("reconnaît la carte des flux et celle qui pose une question", () => {
    expect(estCarteFlux({ manifeste: { editeurFlux: true } })).toBe(true);
    for (const manifeste of [{ editeurFlux: "oui" }, {}, null, undefined]) expect(estCarteFlux({ manifeste })).toBe(false);
    expect(questionDe({ manifeste: { demandeFlux: { execution: "x", etape: "e" } } })).toEqual({ execution: "x", etape: "e" });
    for (const manifeste of [{ demandeFlux: { execution: "x" } }, { demandeFlux: { etape: "e" } }, {}, null, undefined])
      expect(questionDe({ manifeste })).toBeNull();
  });
});

describe("les étapes", () => {
  it("se proposent toutes sauf le départ, chacune une fois", () => {
    const proposees = FAMILLES.flatMap((x) => x.sortes);
    expect([...proposees, "depart"].sort()).toEqual(Object.keys(SORTES).sort());
  });

  it("ont leurs sorties, en français", () => {
    expect(sorties("agent")).toEqual(["sortie", "erreur"]);
    expect(sorties("depart")).toEqual(["sortie"]);
    expect(sorties("reunir")).toEqual(["sortie"]);
    expect(sorties("condition")).toEqual(["oui", "non"]);
    expect(sorties("validation")).toEqual(["accepte", "refuse", "erreur"]);
    expect(sorties("boucle")).toEqual(["encore", "fini"]);
    expect(sorties("resultat")).toEqual([]);
    expect(["sortie", "erreur", "oui", "non", "accepte", "refuse", "encore", "fini", "autre"].map(libelleSortie)).toEqual([
      "Ensuite", "En cas d'échec", "Oui", "Non", "Accepté", "Refusé", "Chaque tour", "Fini", "autre",
    ]);
  });

  it("lancent des recettes du projet, une par ligne", () => {
    const projet = ["construire", "deployer", "montrer", "tester"];
    expect(autresRecettes("", projet)).toEqual(["construire", "montrer", "tester"]);
    expect(autresRecettes(" tester ? \nconstruire?\nautre", projet)).toEqual(["montrer"]);
    expect(ajouterRecette("", "tester")).toBe("tester");
    expect(ajouterRecette("construire?\n\n", "tester")).toBe("construire?\ntester");
  });

  it("s'enchaînent toutes faites, du code à l'avis", () => {
    expect(MORCEAUX.map((m) => [m.nom, m.sorte])).toEqual([
      ["Compiler", "script"],
      ["Images", "script"],
      ["Déployer", "script"],
      ["Avis", "validation"],
    ]);
    const avis = MORCEAUX[3];
    expect(paramsDuMorceau(MORCEAUX[1], undefined)).toEqual({ langage: "image", delai: 3600 });
    expect(paramsDuMorceau(avis, undefined).apercu).toBe("montrer");
    // Après un déploiement, c'est lui qu'on regarde.
    const apres = (langage: string): Noeud => ({ id: "x", sorte: "script", nom: "Mes services", x: 0, y: 0, params: { langage } });
    expect(paramsDuMorceau(avis, apres("services")).apercu).toBe("{{ mes-services.sortie.recette }}");
    expect(paramsDuMorceau(avis, apres("recette")).apercu).toBe("montrer");
    expect(paramsDuMorceau(MORCEAUX[0], apres("services"))).toEqual({ langage: "recette", code: "construire", delai: 3600 });
  });

  it("distinguent le code écrit des recettes nommées", () => {
    const du = (langage: string) => estDuCode({ params: { langage } });
    expect(["shell", "python", "javascript", "rust"].map(du)).toEqual([true, true, true, true]);
    expect(["recette", "image", "services"].map(du)).toEqual([false, false, false]);
  });

  it("disent ce qu'elles font des services", () => {
    const dit = (params: Record<string, unknown>) => resumeEtape({ id: "x", sorte: "script", nom: "x", x: 0, y: 0, params }, String, "f");
    expect(dit({ langage: "image" })).toBe("Fabrique les images des services");
    expect(dit({ langage: "services" })).toBe("Lance les services");
    expect(dit({ langage: "services", code: " boutique " })).toBe("Lance les services de « boutique »");
    expect(dit({ langage: "shell", code: "ls" })).toBe("ls");
  });

  it("naissent réglées pour partir", () => {
    expect(paramsNeufs("agent", "Zoé")).toEqual({ agent: "Zoé" });
    expect(paramsNeufs("agent", undefined)).toEqual({});
    expect(paramsNeufs("script", "Zoé")).toEqual({ langage: "shell" });
    expect(paramsNeufs("saisie", "")).toEqual({ champs: [{ nom: "reponse", type: "texte_long" }], carte: true });
    expect(paramsNeufs("condition", "")).toEqual({ tests: [{ valeur: "", test: "contient", attendu: "" }] });
    expect(paramsNeufs("boucle", "")).toEqual({ tours: 3 });
    expect(paramsNeufs("publier", "")).toEqual({ portee: "projet" });
    expect(paramsNeufs("lire", "Zoé")).toEqual({});
  });

  it("ont un nom libre", () => {
    expect(nomLibre("Agent", [])).toBe("Agent");
    expect(nomLibre("Agent", ["agent", "Agent 2"])).toBe("Agent 3");
  });

  it("un nom s'écrit comme au moteur", () => {
    expect(identifiant("  Compter les Mots ! ")).toBe("compter-les-mots");
    expect(identifiant("àâäéèêëîïôöùûüç")).toBe("aaaeeeeiioouuuc");
    expect(identifiant("À l'École, n° 3")).toBe("a-l-ecole-n-3");
    expect(identifiant("???")).toBe("");
    expect(identifiant("a".repeat(39) + " bcd")).toBe("a".repeat(39));
    expect(identifiant("x".repeat(50))).toHaveLength(40);
  });

  it("se résument sous leur nom", () => {
    const dire = (sorte: Sorte, params: Record<string, unknown> = {}) => resumeEtape(n("x", sorte, params), titre, "Mon flux");
    expect(dire("depart")).toBe("Quand tu le lances");
    expect(dire("depart", { champs: [{ nom: "a" }, { nom: "b" }] })).toBe("Demande a, b");
    expect(dire("depart", { declencheurs: [{ genre: "version_montree" }, { genre: "outil" }] })).toBe("Version montrée, appel d'un agent");
    expect(dire("depart", { champs: [{ nom: "a" }], declencheurs: [{ genre: "commande" }] })).toBe("/mon-flux. Demande a");
    expect(dire("agent")).toBe("");
    expect(dire("agent", { agent: "Zoé", consigne: "\n  Écris.\nBien." })).toBe("Zoé : Écris.");
    expect(dire("agent", { neuf: true, consigne: "Va" })).toBe("Agent jetable : Va");
    expect(dire("agent", { neuf: true, agent: "Zoé" })).toBe("Agent jetable, comme Zoé");
    expect(dire("agent", { neuf: true, copie: true, consigne: "Va" })).toBe("Agent jetable, dans sa copie : Va");
    expect(dire("modele", { modele: "m", harness: "h", consigne: "c", texte: "t" })).toBe("m : c");
    expect(dire("modele", { harness: "h", texte: "t" })).toBe("h : t");
    expect(dire("script", { code: "# note\n// autre\n\nnpm test # fin\nls" })).toBe("npm test # fin");
    expect(dire("afficher", { element: "e", texte: "t" })).toBe("Dans « Note e »");
    expect(dire("afficher", { titre: "T", texte: "t" })).toBe("T");
    expect(dire("afficher", { texte: "t" })).toBe("t");
    expect(dire("lire", { element: "e" })).toBe("« Note e »");
    expect(dire("lire", { document: "d" })).toBe("d");
    expect(dire("lire", { fichier: "f" })).toBe("f");
    expect(dire("publier", { sujet: "s" })).toBe("s");
    expect(dire("saisie", { champs: [{ nom: "a" }, { nom: "b" }] })).toBe("a, b");
    expect(dire("validation", { texte: "Bon ?" })).toBe("Bon ?");
    expect(dire("boucle")).toBe("10 tours au plus");
    expect(dire("boucle", { tours: 3 })).toBe("3 tours au plus");
    expect(dire("boucle", { tours: 1 })).toBe("1 tour au plus");
    expect(dire("boucle", { liste: "{{ x }}" })).toBe("Pour chaque élément de {{ x }}");
    expect(dire("sous_flux", { flux: "Autre" })).toBe("Autre");
    expect(dire("resultat")).toBe("La dernière réponse");
    expect(dire("resultat", { refus: true, valeur: "non" })).toBe("Refuse : non");
    expect(dire("resultat", { valeur: "oui" })).toBe("oui");
    expect(dire("reunir")).toBe("Attend toutes les branches");
  });

  it("une condition se lit comme une phrase", () => {
    const tests = [{ valeur: "{{ a }}", test: "est", attendu: 3 }, { test: "est_vide", attendu: "x" }, { valeur: "b", test: "plus_grand" }];
    expect(testsDe(n("c", "condition", { tests: "faux" }))).toEqual([]);
    expect(resumeEtape(n("c", "condition", { tests }), titre, "Mon flux")).toBe("{{ a }} est 3 et la réponse d'avant est vide et b est plus grand que");
    expect(resumeEtape(n("c", "condition", { tests: tests.slice(0, 2), un_seul: true }), titre, "Mon flux")).toBe("{{ a }} est 3 ou la réponse d'avant est vide");
    expect([attend("contient"), attend("est_vrai"), attend("inconnu")]).toEqual([true, false, true]);
  });
});

describe("les déclencheurs", () => {
  it("se disent en quelques mots", () => {
    const dire = (d: unknown) => direDeclencheur(d as Declencheur, "Mon flux", titre);
    expect(dire({ genre: "commande" })).toBe("/mon-flux");
    expect(dire({ genre: "outil" })).toBe("appel d'un agent");
    expect(dire({ genre: "avant_push" })).toBe("avant d'envoyer du code");
    expect(dire({ genre: "version_montree" })).toBe("version montrée");
    expect(dire({ genre: "apres_commit" })).toBe("après un commit");
    expect(dire({ genre: "appel_exterieur" })).toBe("appel de l'extérieur");
    expect(dire({ genre: "fin_de_tour" })).toBe("fin du tour d'un agent");
    expect(dire({ genre: "fin_de_tour", agent: "Zoé" })).toBe("fin du tour de Zoé");
    expect(dire({ genre: "minuteur", minutes: 5 })).toBe("toutes les 5 min");
    expect(dire({ genre: "minuteur" })).toBe("toutes les ? min");
    expect(dire({ genre: "minuteur", heure: "07:30", jours: [1, 4] })).toBe("le lundi, jeudi à 07:30");
    expect(dire({ genre: "evenement", sujet: "x/y" })).toBe("événement x/y");
    expect(dire({ genre: "evenement" })).toBe("événement ?");
    expect(dire({ genre: "element", element: "e" })).toBe("« Note e » change");
    expect(dire({ genre: "fichier", motif: "src/**" })).toBe("fichier src/** change");
    expect(dire({ genre: "fichier" })).toBe("fichier ? change");
    expect(dire({ genre: "astre" })).toBe("déclencheur inconnu");
  });

  it("les jours aussi", () => {
    expect(direJours()).toBe("tous les jours");
    expect(direJours([7, 6, 5, 4, 3, 2, 1])).toBe("tous les jours");
    expect(direJours([5, 1, 2, 3, 4, 1])).toBe("du lundi au vendredi");
    expect(direJours([6, 7])).toBe("le samedi, dimanche");
    expect(direJours([1, 2, 4])).toBe("le lundi, mardi, jeudi");
  });
});

describe("les valeurs qu'une étape peut citer", () => {
  const flux = f(
    [
      n("d", "depart", { champs: [{ nom: "sujet" }, { nom: "agent" }], declencheurs: [{ genre: "commande" }, { genre: "minuteur" }, { genre: "futur" }] }),
      n("a", "agent", { champs: [{ nom: "note" }] }, "Le Juge"),
      n("b", "boucle", {}, "Tour"),
      n("v", "validation", {}, "Accord"),
      n("z", "script"),
      n("seul", "script"),
    ],
    [l("d", "a"), l("a", "b"), l("a", "z", "erreur"), l("b", "v", "encore"), l("v", "b"), l("b", "z", "fini"), l("v", "z", "refuse")],
  );

  it("viennent des étapes d'avant, boucles comprises", () => {
    expect(avant(flux, "z").map((x) => x.id)).toEqual(["d", "a", "b", "v"]);
    expect(avant(flux, "b").map((x) => x.id)).toEqual(["d", "a", "b", "v"]);
    expect(avant(flux, "d")).toEqual([]);
  });

  it("se rangent par origine, la plus proche d'abord", () => {
    const v = valeurs(flux, "z").map((g) => [g.titre, ...g.valeurs.map((x) => x.cite)]);
    expect(v).toEqual([
      ["Juste avant", "{{ precedent }}"],
      ["Au lancement", "{{ entree.sujet }}", "{{ entree.agent }}", "{{ entree.date }}"],
      ["Accord", "{{ accord.sortie }}", "{{ accord.sortie.commentaire }}"],
      ["Tour", "{{ tour.sortie }}", "{{ tour.sortie.tour }}", "{{ tour.sortie.element }}", "{{ tour.sortie.resultats }}"],
      ["Le Juge", "{{ le-juge.sortie }}", "{{ le-juge.sortie.note }}", "{{ le-juge.erreur }}"],
    ]);
    expect(valeurs(flux, "b").map((g) => g.titre)).toEqual(["Juste avant", "Au lancement", "Accord", "Le Juge"]);
    expect(valeurs(f([n("x", "agent")]), "x").map((g) => g.titre)).toEqual(["Juste avant"]);
    const libelles = valeurs(flux, "z").flatMap((g) => g.valeurs.map((x) => x.libelle));
    expect(libelles).toEqual([
      "ce que donne l'étape d'avant", "sujet", "agent", "date", "tout ce qu'elle donne", "ton commentaire", "tout ce qu'elle donne",
      "le numéro du tour", "l'élément du tour", "tous les résultats", "tout ce qu'elle donne", "note", "pourquoi elle a échoué",
    ]);
  });

  it("suivent l'étape qu'on renomme", () => {
    const v = { a: "{{ juge.sortie.x }} et {{Juge}} et {{ juges.sortie }}", b: [{ c: "{{juge .erreur}}" }], n: 3, z: null };
    expect(renommerCitations(v, "Juge", "Le Relecteur")).toEqual({
      a: "{{ le-relecteur.sortie.x }} et {{le-relecteur}} et {{ juges.sortie }}",
      b: [{ c: "{{le-relecteur .erreur}}" }],
      n: 3,
      z: null,
    });
    expect(renommerCitations("{{ }}", "Juge", "x")).toBe("{{ }}");
  });
});

describe("essayer une étape seule", () => {
  const a = n("a", "agent", {}, "Le Juge");
  const cles = (x: Noeud) => sources(f([a, x]), x).map((s) => s.cle);

  it("demande ce qu'elle cite, une fois", () => {
    const x = n("x", "agent", {
      consigne: "{{ entree.sujet }} {{ le-juge.sortie.note }} {{Le Juge.sortie}} {{ inconnue.sortie }} {{ entree }}",
      champs: [{ aide: "{{ precedent }}" }], essais: 2, rien: null,
    });
    expect(sources(f([a, x]), x)).toEqual([
      { cle: "entree.sujet", libelle: "Au lancement : sujet" },
      { cle: "Le Juge", libelle: "Donné par « Le Juge »" },
      { cle: "precedent", libelle: "L'étape d'avant" },
    ]);
  });

  it("et l'étape d'avant quand elle s'en sert sans le dire", () => {
    expect(cles(n("x", "script", { code: "{{ entree.x }}" }))).toEqual(["precedent"]);
    expect(cles(n("x", "script", { entree: "{{ entree.x }}" }))).toEqual(["entree.x"]);
    expect(cles(n("x", "condition", { tests: [{ valeur: "{{ entree.x }}", test: "est" }] }))).toEqual(["entree.x"]);
    expect(cles(n("x", "condition", { tests: [{ test: "est_vrai" }] }))).toEqual(["precedent"]);
    expect(cles(n("x", "resultat"))).toEqual(["precedent"]);
    expect(cles(n("x", "resultat", { valeur: "fixe" }))).toEqual([]);
    expect(cles(n("x", "agent"))).toEqual([]);
  });

  it("range les exemples comme le moteur les lit", () => {
    expect(exemple({ "entree.n": "3", "entree.t": "trois", precedent: '{"a":1}', "Le Juge": "oui" })).toEqual({
      entree: { n: 3, t: "trois" }, precedent: { a: 1 }, etapes: { "Le Juge": "oui" },
    });
    expect(exemple({})).toEqual({ entree: {}, precedent: null, etapes: {} });
  });
});

describe("les cartes des flux", () => {
  it("se reconnaissent à leur manifeste", () => {
    expect(estDesFlux({ manifeste: { editeurFlux: true } })).toBe(true);
    expect(estDesFlux({ manifeste: { demandeFlux: { execution: "e", etape: "n" } } })).toBe(true);
    expect(estDesFlux({ manifeste: { flux: ["*"] } })).toBe(false);
    expect(estDesFlux({})).toBe(false);
  });
});

describe("un flux neuf", () => {
  it("demande quelque chose à l'agent du projet", () => {
    const x = fluxNeuf("Mon flux", "Zoé");
    expect([x.nom, x.description]).toEqual(["Mon flux", ""]);
    expect(entreeDe(x)).toEqual([{ nom: "demande", type: "texte_long" }]);
    expect(declencheursDe(x)).toEqual([]);
    expect(x.noeuds.map((e) => [e.id, e.sorte, e.nom, e.x, e.y])).toEqual([["depart", "depart", "Départ", 0, 0], ["agent", "agent", "Travail", 300, 0]]);
    expect(x.noeuds[1].params).toEqual({ agent: "Zoé", consigne: "{{ entree.demande }}" });
    expect(x.liens).toEqual([{ id: "lien", de: "depart", sortie: "sortie", vers: "agent" }]);
    expect(fluxNeuf("F", undefined).noeuds[1].params).toEqual({ consigne: "{{ entree.demande }}" });
    expect(entreeDe(f([]))).toEqual([]);
  });

  it("copié d'un modèle, il reçoit un agent là où il en manque", () => {
    const x = f([n("a", "agent"), n("b", "agent", { agent: "Léo" }), n("c", "agent", { harness: "h" }), n("d", "script", { code: "c" })]);
    const agents = (l: string[]) => confier(x, l).noeuds.map((e) => e.params);
    expect(agents(["Zoé", "léo"])).toEqual([{ agent: "Zoé" }, { agent: "Léo" }, { harness: "h" }, { code: "c" }]);
    // Léo n'est pas dans ce projet.
    expect(agents(["Zoé"])).toEqual([{ agent: "Zoé" }, { agent: "Zoé" }, { harness: "h" }, { code: "c" }]);
    expect(confier(x, [])).toBe(x);
    const sans = (l: string[]) => sansAgent(x, l).map((e) => e.params);
    expect(sans(["ZOÉ", "léo"])).toEqual([x.noeuds[0].params]);
    expect(sans(["Zoé"])).toEqual([x.noeuds[0].params, { agent: "Léo" }]);
  });
});

// Les mots que l'éditeur montre et les noms que le moteur attend : un
// changement doit être voulu, et se relire.
it("garde ses catalogues", () => {
  const etapes = Object.entries(SORTES).map(([sorte, d]) => [
    sorte,
    d,
    sorties(sorte as Sorte).map((x) => `${x} : ${libelleSortie(x)}`),
    paramsNeufs(sorte as Sorte, "Zoé"),
  ]);
  expect({ APPORTE, BORNES_FLUX, FAMILLES, JOURS, LANGAGES, MORCEAUX, TESTS, etapes }).toMatchSnapshot();
});

it("écrit chaque accent sans lui", () => {
  expect(identifiant("àâäéèêëîïôöùûüç")).toBe("aaaeeeeiioouuuc");
});

it("résume malgré les blancs et ce qui manque", () => {
  const dire = (sorte: Sorte, params: Record<string, unknown>) => resumeEtape(n("x", sorte, params), titre, "Mon flux");
  expect(dire("sous_flux", { flux: "  relire " })).toBe("relire");
  expect(dire("agent", { consigne: "a\nb" })).toBe("a");
  expect(dire("agent", { consigne: "x", agent: "A" })).toBe("A : x");
  expect(dire("modele", { consigne: "Résume" })).toBe("Résume");
  expect(dire("script", { code: "# un\n   // deux\n  ls  \npwd" })).toBe("ls");
  expect(dire("script", { code: "a#b" })).toBe("a#b");
  expect(dire("condition", { tests: [{ valeur: "v", test: "inconnu", attendu: 1 }] })).toBe("v 1");
});

it("trouve le départ où qu'il soit, et nomme l'étape citée", () => {
  const [a, b, d] = [n("a", "agent", {}, "Un"), n("b", "agent", { consigne: "{{ deux }}", essais: 3, delai: null }, "Trois"), n("d", "depart", { champs: [{ nom: "q" }] })];
  const deux = n("c", "agent", {}, "Deux");
  expect(entreeDe(f([a, d])).map((c) => c.nom)).toEqual(["q"]);
  expect(sources(f([a, deux, b, d]), b)).toEqual([{ cle: "Deux", libelle: "Donné par « Deux »" }]);
  expect(sources(f([a]), n("s", "script", { code: "x" }))).toEqual([{ cle: "precedent", libelle: "L'étape d'avant" }]);
});

describe("en anglais", () => {
  afterEach(() => choisirLangue("fr", {}));

  it("la consigne d'un flux neuf cite le champ du départ, sous son nom traduit", () => {
    choisirLangue("en", { "demande||nom d'un champ, en un mot": "request" });
    const x = fluxNeuf("F", "Zoé");
    expect(entreeDe(x)).toEqual([{ nom: "request", type: "texte_long" }]);
    expect(x.noeuds[1].params.consigne).toBe("{{ entree.request }}");
  });

  it("les tests d'une condition se joignent dans la langue affichée", () => {
    choisirLangue("en", { "{debut} ou {suite}": "{debut} or {suite}", "{debut} et {suite}": "{debut} and {suite}" });
    const tests = ["a", "b", "c"].map((valeur) => ({ valeur, test: "est_vrai" }));
    const dit = (params: Noeud["params"]) => resumeEtape({ id: "c", sorte: "condition", nom: "", x: 0, y: 0, params }, String, "F");
    expect(dit({ tests })).toBe("a est vrai and b est vrai and c est vrai");
    expect(dit({ tests, un_seul: true })).toBe("a est vrai or b est vrai or c est vrai");
    expect(dit({})).toBe("");
  });

  it("une étape et sa consigne se séparent à la façon de la langue", () => {
    choisirLangue("en", { "{debut} : {suite}": "{debut}: {suite}" });
    const dit = (params: Noeud["params"]) => resumeEtape({ id: "a", sorte: "agent", nom: "", x: 0, y: 0, params }, String, "F");
    expect(dit({ agent: "Zoé", consigne: "relis" })).toBe("Zoé: relis");
    expect(dit({ agent: "Zoé" })).toBe("Zoé");
    expect(dit({ consigne: "relis" })).toBe("relis");
  });
});
