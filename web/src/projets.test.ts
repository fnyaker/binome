import { afterEach, describe, expect, it } from "vitest";

import type { ProjectInfo } from "./api";
import { choisirLangue } from "./langues/langue";
import * as P from "./projets";
import type { ModeleProjet, OptionProjet, Plan } from "./projets";
import type { ElementJSON } from "./schema";

const option = (id: string, plus: Partial<OptionProjet> = {}): OptionProjet => ({
  id,
  nom: id.toUpperCase(),
  description: "",
  coche: false,
  agents: [],
  flux: [],
  reglages: [],
  options: [],
  ...plus,
});
const OPTIONS = [
  option("elec", {
    coche: true,
    agents: ["Électronicien"],
    options: [option("signaux", { coche: true, flux: ["Balayage"] }), option("rf", { agents: ["Radio"] })],
  }),
  option("meca", { options: [option("fluides", { coche: true })] }),
  option("firmware", { coche: true }),
];
const modele = (id: string, livre: boolean): ModeleProjet => ({ id, nom: id, version: 1, description: "", livre, options: OPTIONS });

describe("les cases d'un modèle de projet", () => {
  it("part des pré-cochées ; une sous-option jamais sans son option", () => {
    expect(P.precochees(OPTIONS)).toEqual(["elec", "elec/signaux", "firmware"]);
    expect(P.precochees([])).toEqual([]);
  });

  it("décocher une option décoche les siennes, et rien d'autre", () => {
    const autre = [option("elec2", { options: [option("x")] })];
    expect(P.basculer(OPTIONS, ["elec", "elec/signaux", "firmware"], "elec")).toEqual(["firmware"]);
    expect(P.basculer(OPTIONS, ["elec", "elec/signaux", "firmware"], "elec/signaux")).toEqual(["elec", "firmware"]);
    expect(P.basculer([...OPTIONS, ...autre], ["elec", "elec2", "elec2/x"], "elec")).toEqual(["elec2", "elec2/x"]);
  });

  it("cocher une sous-option coche son option ; l'ordre reste celui du modèle", () => {
    expect(P.basculer(OPTIONS, ["firmware"], "elec/rf")).toEqual(["elec", "elec/rf", "firmware"]);
    expect(P.basculer(OPTIONS, ["firmware"], "meca")).toEqual(["meca", "firmware"]);
    expect(P.basculer(OPTIONS, ["elec"], "elec/rf")).toEqual(["elec", "elec/rf"]);
  });

  it("une option déjà posée n'est pas redemandée pour sa sous-option", () => {
    expect(P.basculer(OPTIONS, [], "elec/rf", ["elec"])).toEqual(["elec/rf"]);
    expect(P.basculer(OPTIONS, [], "elec/rf", ["firmware"])).toEqual(["elec", "elec/rf"]);
    // Celle qu'on repose, puis plus : la sous-option neuve garde son option posée.
    expect(P.basculer(OPTIONS, ["elec", "elec/rf"], "elec", ["elec"])).toEqual(["elec/rf"]);
  });

  it("nomme les options, une sous-option avec la sienne", () => {
    expect(P.noms(OPTIONS, ["elec", "meca/fluides", "inconnue"])).toEqual(["ELEC", "MECA › FLUIDES"]);
  });

  it("dit les agents et les flux qu'ajoutent les cases, une fois chacun", () => {
    expect(P.apports(OPTIONS, ["elec", "elec/signaux", "firmware"])).toEqual({ agents: ["Électronicien"], flux: ["Balayage"], reglages: [] });
    const deux = [option("a", { agents: ["X"], flux: ["F"], reglages: ["R"] }), option("b", { agents: ["X"], flux: ["F"], reglages: [] })];
    expect(P.apports(deux, ["a", "b"])).toEqual({ agents: ["X"], flux: ["F"], reglages: ["R"] });
    expect(P.apports(deux, [])).toEqual({ agents: [], flux: [], reglages: [] });
  });

  it("range les livrés avant les gardés, sans groupe vide", () => {
    const [a, b, c] = [modele("a", false), modele("b", true), modele("c", true)];
    expect(P.ranger([a, b, c])).toEqual([
      { titre: "Livrés avec Binome", modeles: [b, c] },
      { titre: "Gardés par toi", modeles: [a] },
    ]);
    expect(P.ranger([b])).toHaveLength(1);
    expect(P.ranger([])).toEqual([]);
  });
});

const boite = (genre: "note" | "carte" | "canevas", titre: string, plus: object = {}) => ({
  x: 10, y: 20, w: 50, h: 40, genre, titre, modele: null, plan: null, ...plus,
});
const PLAN: Plan = {
  largeur: 200,
  hauteur: 100,
  boites: [
    boite("note", "But"),
    boite("carte", "Tâches", { modele: "kanban" }),
    boite("canevas", "Électronique", {
      plan: {
        largeur: 100,
        hauteur: 100,
        boites: [boite("carte", "Schéma"), boite("canevas", "RF", { plan: { largeur: 1, hauteur: 1, boites: [boite("note", "?")] } })],
      },
    }),
  ],
};

describe("l'aperçu du canevas", () => {
  it("compte tout, sous-canevas compris", () => {
    expect(P.compterPlan(PLAN)).toEqual({ carte: 2, note: 2, canevas: 2 });
    expect(P.resumer(PLAN, { agents: ["A"], flux: [], reglages: [] })).toBe("2 cartes, 2 notes, 2 sous-canevas et 1 agent");
    expect(P.resumer({ ...PLAN, boites: PLAN.boites.slice(0, 2) }, { agents: [], flux: [], reglages: [] })).toBe("1 carte et 1 note");
    expect(P.resumer({ ...PLAN, boites: PLAN.boites.slice(0, 1) }, { agents: ["A", "B"], flux: ["F", "G"], reglages: [] })).toBe("1 note, 2 agents et 2 flux");
    expect(P.resumer({ ...PLAN, boites: [] }, { agents: [], flux: [], reglages: ["a", "b"] })).toBe("2 réglages");
    expect(P.resumer({ ...PLAN, boites: [] }, { agents: [], flux: [], reglages: [] })).toBe("Un canevas vide");
  });

  it("étale le canevas et chaque sous-canevas, le chemin dans le nom", () => {
    expect(P.feuilles(PLAN).map((f) => [f.nom, f.plan.boites.length])).toEqual([
      ["Canevas principal", 3],
      ["Électronique", 2],
      ["Électronique › RF", 1],
    ]);
    // Un sous-canevas vide n'a rien à montrer.
    const vide = { ...PLAN, boites: [boite("canevas", "Vide", { plan: { largeur: 1, hauteur: 1, boites: [] } }), boite("canevas", "Rien")] };
    expect(P.feuilles(vide).map((f) => f.nom)).toEqual(["Canevas principal"]);
  });

  it("un cadre se dessine derrière ce qu'il contient ; plié, il n'a que son titre", () => {
    const dedans = { largeur: 60, hauteur: 60, boites: [boite("note", "Dedans"), boite("carte", "C")] };
    const cadre = { ...boite("note", "Tri", { plan: dedans }), genre: "cadre" as const, w: 300, h: 200 };
    const sous = { largeur: 9, hauteur: 9, boites: [cadre] };
    const plan: Plan = { largeur: 400, hauteur: 400, boites: [boite("note", "But"), cadre, boite("canevas", "S", { plan: sous })] };
    const [racine, la] = P.feuilles(plan);
    const vu = (p: Plan) => p.boites.map((b) => [b.titre, b.x, b.y, b.h]);
    expect(vu(racine.plan)).toEqual([["Tri", 10, 20, 200], ["But", 10, 20, 40], ["S", 10, 20, 40], ["Dedans", 44, 108, 40], ["C", 44, 108, 40]]);
    expect(racine.plan.boites[0].plan).toBeNull();
    expect(vu(la.plan).map(([t]) => t)).toEqual(["Tri", "Dedans", "C"]);
    expect(P.compterPlan(plan)).toEqual({ carte: 2, note: 3, canevas: 1 });
    expect(P.iconeBoite(cadre)).toBe("cadre");
    expect(vu(P.aplatir({ ...plan, boites: [{ ...cadre, plie: true }, { ...cadre, plan: null }] }))).toEqual([["Tri", 10, 20, 44], ["Tri", 10, 20, 200]]);
  });

  it("place chaque boîte en pourcentage de son plan", () => {
    expect(P.placer(PLAN.boites[0], PLAN)).toEqual({ left: "5%", top: "20%", width: "25%", height: "40%" });
  });

  it("donne à chaque boîte l'icône de ce qu'elle deviendra", () => {
    expect(PLAN.boites.map(P.iconeBoite)).toEqual(["note", "colonnes", "sousCanevas"]);
    expect(P.iconeBoite(boite("carte", "Maison", { modele: "a-moi" }))).toBe("carte");
    expect(P.iconeBoite(boite("carte", "Sans modèle"))).toBe("carte");
  });
});

describe("ajouter au projet", () => {
  const el = (canvas: string, target?: string) => ({ canvas, target }) as ElementJSON;

  it("montre ce qui est posé, pas ce que contient un sous-canevas posé avec", () => {
    const elements = { p: el("root", "c1"), dedans: el("c1"), sous: el("c1", "c2"), fond: el("c2"), a: el("autre") };
    expect(P.racines(elements, ["dedans", "p", "sous", "fond", "a", "parti"])).toEqual(["p", "a"]);
  });

  it("dit ce qui a été ajouté", () => {
    expect(P.phraseAjout(["Électronique"], { agents: [], flux: [], reglages: [] })).toBe("Ajouté : Électronique.");
    expect(P.phraseAjout(["Qualité", "Relecteur"], { agents: ["A"], flux: ["F"], reglages: [] })).toBe("Ajouté : Qualité, Relecteur (1 agent et 1 flux).");
  });

  it("dit quel agent n'a pas pu venir, faute de harness", () => {
    expect(P.agentsAbsents(["Relecteur", "Testeur", "Chef"], [" chef "], ["Testeur"])).toEqual(["Relecteur"]);
    expect(P.direAbsents([])).toBe("");
    expect(P.direAbsents(["Relecteur"])).toBe("Agent pas créé : Relecteur. Choisis d'abord un harness par défaut dans les Réglages.");
    expect(P.direAbsents(["A", "B"])).toBe("Agents pas créés : A et B. Choisis d'abord un harness par défaut dans les Réglages.");
  });

  it("sait ce que le projet a déjà, de son modèle et des autres", () => {
    const recu = { id: "m", nom: "M", version: 1, options: ["a"], autres: { n: ["b"] } };
    expect([P.dejaPosees(recu, "m"), P.dejaPosees(recu, "n"), P.dejaPosees(recu, "x")]).toEqual([["a"], ["b"], []]);
    expect(P.dejaPosees({ ...recu, autres: undefined }, "n")).toEqual([]);
    expect([P.dejaPosees(null, "m"), P.dejaPosees(undefined, undefined)]).toEqual([[], []]);
  });

  it("ne retient que les agents venus avec l'ajout, nommés par le moteur", () => {
    const [a, b, c] = ["a", "b", "c"].map((id) => ({ id, name: id.toUpperCase() }) as ProjectInfo["agents"][0]);
    expect(P.agentsAjoutes([a], [a, b, c], ["B"])).toEqual([b]);
    expect(P.agentsAjoutes([a], [a, b, c], ["C"])).toEqual([c]);
    // Il portait déjà ce nom : le moteur ne l'a pas créé.
    expect(P.agentsAjoutes([a], [a, b], ["A"])).toEqual([]);
  });

  it("les réglages d'un projet repartent entiers, avec une autre liste d'agents", () => {
    const info = {
      id: "p", name: "P", createdAt: "", updatedAt: "", agents: [], projectOptions: "refuser", accent: "#112233", archived: true, workdir: "/w",
      extraFolders: [{ path: "/a", name: "a", write: true }], mcpServers: [{ name: "s" }],
    } as unknown as ProjectInfo;
    const a = { id: "a", name: "A" } as ProjectInfo["agents"][0];
    expect(P.avecAgents(info, [a])).toEqual({
      agents: [a], projectOptions: "refuser", accent: "#112233", archived: true, workdir: "/w",
      extraFolders: info.extraFolders, mcpServers: info.mcpServers,
    });
    expect(P.avecAgents({ ...info, projectOptions: null, accent: undefined, archived: undefined, workdir: undefined, extraFolders: undefined, mcpServers: undefined }, [])).toEqual({
      agents: [], accent: null, archived: false, workdir: null, extraFolders: [], mcpServers: [],
    });
  });
});

describe("en anglais", () => {
  afterEach(() => choisirLangue("fr", {}));

  it("les listes et les comptes suivent la langue", () => {
    choisirLangue("en", {
      "{n} agent": { one: "{n} agent", other: "{n} agents" },
      "{n} flux": { one: "{n} flow", other: "{n} flows" },
      "{n} réglage": { one: "{n} setting", other: "{n} settings" },
      "Ajouté : {options} ({plus}).": "Added: {options} ({plus}).",
    });
    expect(P.phraseAjout(["Q"], { agents: ["A"], flux: ["F", "G"], reglages: ["r"] })).toBe("Added: Q (1 agent, 2 flows, and 1 setting).");
  });
});
