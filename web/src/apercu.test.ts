import { describe, expect, it } from "vitest";

import {
  type Execution,
  TAILLES,
  type TableauRecettes,
  adresseDe,
  apercuDe,
  avisAttendus,
  carteApercu,
  cadrer,
  DONNEES,
  demandes,
  dire,
  direEchec,
  enCours,
  enEchec,
  direAttente,
  direService,
  direPort,
  finJournal,
  manque,
  portAnnonce,
  quoi,
  relecture,
  sansPage,
} from "./apercu";

const execution = (e: Partial<Execution>): Execution => ({
  id: "1",
  recette: "montrer",
  commande: "npm run dev",
  serveur: true,
  agent: null,
  etat: "prete",
  code: null,
  duree: 1,
  resume: null,
  montree: null,
  page: true,
  ecran: false,
  bureau: false,
  services: false,
  avis: null,
  interlocuteur: null,
  ...e,
});

describe("la carte Aperçu", () => {
  it("se reconnaît à son manifeste", () => {
    expect(apercuDe({ manifeste: { apercu: "montrer" } })).toBe("montrer");
    for (const manifeste of [undefined, null, "x", {}, { apercu: 3 }, { apercu: "" }]) {
      expect(apercuDe({ manifeste })).toBeNull();
    }
  });

  it("dit quels avis attendent, et dans quelle carte répondre", () => {
    const interlocuteur = { id: "a1", nom: "Assistant", harness: "x" };
    const attendu = execution({ avis: "", montree: "1", interlocuteur });
    const cartes = {
      n: { canvas: "root", manifeste: null },
      autre: { canvas: "root", manifeste: { apercu: "site" } },
      c: { canvas: "sous", manifeste: { apercu: "montrer" } },
    };
    expect(avisAttendus([attendu, { ...attendu, recette: "site", avis: "Va ?" }], cartes)).toEqual([
      { recette: "montrer", question: "", nom: "Assistant", carte: "c", canevas: "sous" },
      { recette: "site", question: "Va ?", nom: "Assistant", carte: "autre", canevas: "root" },
    ]);
    for (const sans of [{ avis: null }, { montree: null }, { interlocuteur: null }, { recette: "sans carte" }]) {
      expect(avisAttendus([{ ...attendu, ...sans }], cartes)).toEqual([]);
    }
  });

  it("montre la page entière dans la place qu'elle a", () => {
    expect(TAILLES.map((t) => t.id)).toEqual(["pc", "tablette", "telephone"]);
    // Le téléphone tient en hauteur : c'est elle qui décide.
    expect(cadrer("telephone", 800, 422)).toEqual({ largeur: 390, hauteur: 844, echelle: 0.5 });
    expect(cadrer("tablette", 410, 4000)).toEqual({ largeur: 820, hauteur: 1180, echelle: 0.5 });
    // Jamais agrandie.
    expect(cadrer("telephone", 2000, 2000).echelle).toBe(1);
    // L'ordinateur remplit la carte : au moins 1280 de large, réduit au besoin.
    expect(cadrer("pc", 640, 400)).toEqual({ largeur: 1280, hauteur: 800, echelle: 0.5 });
    expect(cadrer("pc", 1600, 900)).toEqual({ largeur: 1600, hauteur: 900, echelle: 1 });
    // Pas encore mesurée.
    expect(cadrer("pc", 0, 0)).toEqual({ largeur: 1280, hauteur: 0, echelle: 1 });
    expect(cadrer("telephone", 0, 0).echelle).toBe(1);
  });

  it("dit l'état en mots", () => {
    expect(dire(undefined)).toBe("Pas lancée");
    const mots = (
      [
        ["preparation", "Se prépare"],
        ["en-cours", "Démarre"],
        ["prete", "En marche"],
        ["reussie", "Réussie"],
        ["echouee", "Échouée"],
        ["arretee", "Arrêtée"],
        ["trop-longue", "Trop longue"],
      ] as const
    ).map(([etat, mot]) => [dire(execution({ etat })), mot]);
    for (const [vu, attendu] of mots) expect(vu).toBe(attendu);
    expect(dire(execution({ etat: "en-cours", serveur: false }))).toBe("En cours");
  });

  it("dit pourquoi l'application ne se montre pas", () => {
    expect(enEchec(undefined)).toBe(false);
    expect(enEchec(execution({}))).toBe(false);
    expect(enEchec(execution({ etat: "echouee" }))).toBe(true);
    expect(enEchec(execution({ etat: "trop-longue" }))).toBe(true);
    expect(direEchec(execution({ etat: "echouee", montree: "0" }))).toContain("voici la dernière qui marche");
    expect(direEchec(execution({ etat: "trop-longue" }))).toBe("L'application n'a pas répondu à temps.");
    expect(direEchec(execution({ etat: "echouee", code: 0 }))).toBe("L'application s'est arrêtée (code 0).");
    expect(direEchec(execution({ etat: "echouee" }))).toBe("L'application s'est arrêtée.");
  });

  it("sans page seulement une fois montrée, pas pendant qu'elle s'arrête", () => {
    const e = { etat: "prete", montree: "1", page: false } as const;
    expect(sansPage(execution(e))).toBe(true);
    expect(sansPage(execution({ ...e, page: true }))).toBe(false);
    expect(sansPage(execution({ ...e, montree: null }))).toBe(false);
    expect(sansPage(execution({ ...e, etat: "arretee" }))).toBe(false);
    expect(sansPage(undefined)).toBe(false);
  });

  it("lit le port que l'application annonce", () => {
    for (const [journal, port] of [
      ["Local: http://localhost:3000/", 3000],
      ["http://127.0.0.1:80", 80],
      ["sur 0.0.0.0:8080", 8080],
      ["http://[::1]:5173/ et http://[::]:5174/", 5174],
      ["Listening on port 4000", 4000],
      ["Port: 4001", 4001],
      ["PORT=4002", 4002],
      ["http://localhost:3000 puis port 3001", 3001],
      ["prêt en 300 ms", null],
      ["http://exemple.fr:8080", null],
      ["localhost:99999", null],
      ["localhost:65535", 65535],
      ["localhost:65536", null],
      ["localhost:00", null],
      ["localhost:123456", null],
      ["support 3000", null],
      ["", null],
    ] as const) {
      expect(portAnnonce(journal), journal).toBe(port);
    }
  });

  it("garde la fin d'un journal", () => {
    expect(finJournal("a\nb\nc\n\n", 2)).toBe("b\nc");
    expect(finJournal("a", 2)).toBe("a");
  });

  it("écrit la demande à la place de l'humain", () => {
    expect(demandes.preparer("site")).toContain("la recette « site »");
    expect(demandes.preparer("site")).toContain("demander_avis");
    const c = demandes.corriger("montrer", " Error: x \n");
    expect(c).toMatch(/recette « montrer »[^]*\n\n```\nError: x\n```$/);
    expect(demandes.corriger("montrer", " ")).toContain("Rien d'écrit dans le journal.");
  });

  it("sait ce qui tourne encore", () => {
    expect(enCours(undefined)).toBe(false);
    expect((["preparation", "en-cours", "prete"] as const).every((etat) => enCours(execution({ etat })))).toBe(true);
    expect((["reussie", "echouee", "arretee", "trop-longue"] as const).some((etat) => enCours(execution({ etat })))).toBe(false);
  });

  it("ne sert une adresse que si une version répond", () => {
    const adresses = { montrer: "http://apercu-a.localhost:7071/" };
    expect(adresseDe(adresses, execution({ montree: "1" }))).toBe(adresses.montrer);
    expect(adresseDe(adresses, execution({}))).toBeNull();
    expect(adresseDe(adresses, undefined)).toBeNull();
    expect(adresseDe({}, execution({ montree: "1" }))).toBeNull();
    // Sur le bureau, ou sans page : rien à montrer ici.
    expect(adresseDe(adresses, execution({ montree: "1", page: false }))).toBeNull();
  });
});

describe("la relecture des recettes", () => {
  const tableau = (etat: Execution["etat"]): TableauRecettes => ({
    recettes: {},
    erreur: null,
    proposees: null,
    applications: [],
    executions: [execution({ etat })],
    adresses: {},
  });
  it("rend ce que dit le moteur", async () => {
    const r = relecture(async () => tableau("prete"));
    r.recevoir([execution({ etat: "en-cours" })]);
    expect(await r.lire()).toEqual(tableau("prete"));
  });
  it("garde l'état annoncé pendant la lecture : la réponse est plus vieille", async () => {
    let repondre = (_: TableauRecettes) => {};
    const r = relecture(() => new Promise<TableauRecettes>((ok) => (repondre = ok)));
    const lu = r.lire();
    r.recevoir([execution({ etat: "prete" })]);
    r.recevoir([execution({ etat: "arretee" })]);
    repondre({ ...tableau("prete"), erreur: "x" });
    expect(await lu).toEqual({ ...tableau("arretee"), erreur: "x" });
  });
});

describe("une fenêtre, des services", () => {
  it("disent ce qu'ils lancent", () => {
    expect(quoi({ commande: "npm test" })).toBe("npm test");
    expect(quoi({ compose: "srv/compose.yaml" })).toBe("Services de srv/compose.yaml");
    expect(quoi({})).toBe("");
  });

  it("disent où ils en sont", () => {
    expect(dire(execution({ bureau: true }))).toBe("Sur ton bureau");
    expect(dire(execution({ bureau: true, etat: "arretee" }))).toBe("Arrêtée");
    const attente = (e: Partial<Execution>) => direAttente(execution({ etat: "en-cours", ...e }), 3000);
    expect(attente({ ecran: true })).toBe(
      "Pas encore de fenêtre. Une première compilation peut être longue ; sinon, vérifie que l'application en ouvre une.",
    );
    expect(attente({ services: true })).toBe("Pas encore de réponse. Télécharger ou fabriquer les images peut prendre plusieurs minutes.");
    expect(attente({})).toContain("l'application doit écouter le port 3000.");
    expect(direAttente(execution({}), undefined)).toContain("le port $PORT.");
    const echec = (e: Partial<Execution>) => direEchec(execution({ etat: "echouee", ...e }));
    expect(echec({ services: true })).toBe("Les services ne tournent pas.");
    expect(echec({ ecran: true, etat: "trop-longue" })).toBe("L'application n'a ouvert aucune fenêtre.");
    expect(echec({ services: true, etat: "trop-longue" })).toBe("Les services ne sont pas prêts à temps.");
  });

  it("nomment ce qui manque", () => {
    expect(manque("Il manque de quoi. Paquets Debian : openbox x11-utils.")).toBe(
      "Il manque des paquets sur ce PC. Sous Debian ou Ubuntu : sudo apt install openbox x11-utils",
    );
    expect(manque("x: error while loading shared libraries: libgtk-4.so.1: cannot open shared object file: No such file")).toBe(
      "Il manque la bibliothèque libgtk-4.so.1 : ajoute son paquet Debian à « paquets » dans .binome/recettes.json.",
    );
    expect(manque("ModuleNotFoundError: No module named 'gi.repository'")).toBe(
      "Il manque le module Python « gi.repository » : ajoute son paquet Debian à « paquets » dans .binome/recettes.json.",
    );
    expect(manque("Error: autre chose")).toBeNull();
    expect(manque(null)).toBeNull();
  });

  it("donnent l'adresse d'un service sur ce PC", () => {
    expect(direPort({ conteneur: 80, pc: 8080 })).toBe("127.0.0.1:8080");
    expect(direPort({ conteneur: 5432, pc: null })).toBe("port 5432, entre services");
  });

  it("disent l'état d'un service en un mot", () => {
    const vu = (etat: string, detail = "") => direService({ nom: "a", image: null, fabrique: false, etat, detail, ports: [] });
    expect(vu("running", "Up 3 s")).toEqual({ mot: "En marche", ton: "marche" });
    expect(vu("running", "Up 3 s (unhealthy)")).toEqual({ mot: "En mauvaise santé", ton: "danger" });
    expect(vu("exited", "Exited (0) 2 s ago")).toEqual({ mot: "Fini", ton: "" });
    expect(vu("exited", "Exited (1) 2 s ago")).toEqual({ mot: "Arrêté", ton: "danger" });
    expect(vu("absent")).toEqual({ mot: "Pas encore là", ton: "" });
    expect(vu("restarting")).toEqual({ mot: "Démarre", ton: "" });
  });

  it("demandent à l'agent ce qui convient", () => {
    expect(demandes.services("compose.yaml", "- a : privileged")).toBe(
      "Les services de compose.yaml ne partent pas. Corrige-les sans rien ouvrir de plus sur le PC, puis relance-les avec deployer.\n\n```\n- a : privileged\n```",
    );
  });
});

describe("la carte d'une recette", () => {
  it("connaît la recette des données d'essai", () => {
    expect(DONNEES).toBe("donnees");
  });

  it("est la première qui la montre", () => {
    const cartes = { a: { manifeste: null }, b: { manifeste: { apercu: "site" } }, c: { manifeste: { apercu: "site" } } };
    expect(carteApercu(cartes, "site")).toBe("b");
    expect(carteApercu(cartes, "montrer")).toBeNull();
  });
});
