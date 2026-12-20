import { describe, expect, it } from "vitest";

import type { ExtraFolder, ProjectAgent } from "./api";
import * as D from "./dossiers";

const f = (path: string, name: string, write = false): ExtraFolder => ({ path, name, write });
const agent = (id: string, folders?: string[] | null): ProjectAgent => ({
  id,
  name: id,
  harness: "opencode",
  model: null,
  effort: null,
  ...(folders === undefined ? {} : { folders }),
});

describe("nom d'un dossier", () => {
  it("accepte un nom sûr, comme le moteur", () => {
    for (const name of ["Docs", "Mes documents", "été-2026_v1.2", "x".repeat(64), "é".repeat(64)]) {
      expect(D.folderNameError([], -1, name), name).toBeNull();
    }
  });

  it("refuse un nom vide, trop long, caché ou avec un séparateur", () => {
    expect(D.folderNameError([], -1, "  ")).toBe("un dossier doit avoir un nom");
    expect(D.folderNameError([], -1, "x".repeat(65))).toBe(
      `le nom de dossier « ${"x".repeat(65)} » dépasse 64 caractères`,
    );
    for (const name of [".", "..", ".cache"]) {
      expect(D.folderNameError([], -1, name)).toBe(`le nom de dossier « ${name} » ne peut pas commencer par un point`);
    }
    for (const name of ["a/b", "a\\b", "a:b", "a,b", "a\nb", "a\u007fb"]) {
      expect(D.folderNameError([], -1, name), JSON.stringify(name)).toBe(
        `le nom de dossier « ${name} » ne peut contenir ni / ni \\ ni : ni , ni caractère de contrôle`,
      );
    }
    // Les espaces autour ne comptent pas.
    expect(D.folderNameError([], -1, ` ${"x".repeat(64)} `)).toBeNull();
    expect(D.folderNameError([], -1, " .cache")).toContain("point");
  });

  it("refuse un nom déjà pris par un autre dossier, casse ignorée", () => {
    const list = [f("/a", "Docs"), f("/b", "Code")];
    expect(D.folderNameError(list, 1, " docs ")).toBe("deux dossiers s'appellent « docs »");
    expect(D.folderNameError(list, 0, "DOCS")).toBeNull();
    expect(D.folderNameError(list, -1, "Code")).toBe("deux dossiers s'appellent « code »");
    // Un nom enregistré avec des espaces autour compte aussi.
    expect(D.folderNameError([f("/a", " Docs ")], -1, "docs")).toBe("deux dossiers s'appellent « docs »");
  });
});

describe("ajout d'un dossier", () => {
  it("prend le dernier élément du chemin pour nom, rendu unique et sûr", () => {
    expect(D.baseName("/maison/Documents")).toBe("Documents");
    expect(D.baseName("/maison/Documents/")).toBe("Documents");
    expect(D.baseName("/")).toBe("");
    expect(D.safeName("a:b,c/d")).toBe("a-b-c-d");
    expect(D.safeName("..cache")).toBe("cache");
    expect(D.safeName("v1.2..3")).toBe("v1.2..3");
    expect(D.safeName("  ")).toBe("Dossier");
    expect(D.safeName("x".repeat(70))).toBe("x".repeat(64));
    expect(D.uniqueFolderName([f("/a", "Docs"), f("/b", "docs 2")], "Docs")).toBe("Docs 3");
    expect(D.uniqueFolderName([], "Docs")).toBe("Docs");
    // Le suffixe tient dans les 64 caractères.
    const long = "y".repeat(64);
    expect(D.uniqueFolderName([f("/a", long)], long)).toBe(`${"y".repeat(62)} 2`);
  });

  it("ajoute en lecture seule, une fois par chemin", () => {
    const list = D.addFolder([], "/maison/Documents");
    expect(list).toEqual([f("/maison/Documents", "Documents", false)]);
    const two = D.addFolder(list, "/disque/Documents");
    expect(two[1]).toEqual(f("/disque/Documents", "Documents 2", false));
    expect(D.addFolder(two, "/maison/Documents")).toBe(two);
    expect(D.addFolder([], "/")).toEqual([f("/", "Dossier", false)]);
  });

  it("renomme, change le droit et retire sans toucher aux autres", () => {
    const list = [f("/a", "A"), f("/b", "B")];
    expect(D.renameFolder(list, 1, "  Bis ")).toEqual([f("/a", "A"), f("/b", "Bis")]);
    expect(D.setFolderWrite(list, 0, true)).toEqual([f("/a", "A", true), f("/b", "B")]);
    expect(D.removeFolder(list, 0)).toEqual([f("/b", "B")]);
    expect(list).toEqual([f("/a", "A"), f("/b", "B")]);
  });
});

describe("héritage", () => {
  it("le projet s'ajoute aux réglages et remplace un dossier du même nom", () => {
    const app = [f("/a", "A"), f("/b", "B")];
    const project = [f("/c", "C", true), f("/b2", "b", true)];
    expect(D.effectiveFolders(app, project)).toEqual([f("/a", "A"), f("/b2", "b", true), f("/c", "C", true)]);
    expect(D.inherited(app, project)).toEqual([
      { folder: f("/a", "A"), replaced: false },
      { folder: f("/b", "B"), replaced: true },
    ]);
    expect(D.effectiveFolders(app, [])).toEqual(app);
    expect(D.effectiveFolders([], project)).toEqual(project);
  });
});

describe("dossiers d'un agent", () => {
  it("voit tout sans sélection, sinon sa sélection", () => {
    expect(D.agentSees(agent("a"), "Docs")).toBe(true);
    expect(D.agentSees(agent("a", null), "Docs")).toBe(true);
    expect(D.agentSees(agent("a", ["docs"]), "Docs")).toBe(true);
    expect(D.agentSees(agent("a", ["Code"]), "Docs")).toBe(false);
    expect(D.agentSees(agent("a", []), "Docs")).toBe(false);
  });

  it("passe de tous à une sélection, et revient", () => {
    const agents = [agent("a"), agent("b")];
    const picked = D.setSelection(agents, "a", ["Docs", "Code"]);
    expect(picked[0].folders).toEqual(["Docs", "Code"]);
    expect(picked[1]).toBe(agents[1]);
    const all = D.setSelection(picked, "a", null);
    expect(all[0].folders).toBeNull();
  });

  it("coche et décoche un dossier de la sélection", () => {
    const agents = [agent("a", ["Docs"]), agent("b")];
    expect(D.toggleFolder(agents, "a", "Code")[0].folders).toEqual(["Docs", "Code"]);
    expect(D.toggleFolder(agents, "a", "docs")[0].folders).toEqual([]);
    const two = [agent("a", ["Docs", "Code"])];
    expect(D.toggleFolder(two, "a", "docs")[0].folders).toEqual(["Code"]);
    expect(D.toggleFolder(two, "a", "Notes")[0].folders).toEqual(["Docs", "Code", "Notes"]);
    // Sans sélection, rien à cocher : la liste ne change pas.
    expect(D.toggleFolder(agents, "b", "Docs")).toBe(agents);
    expect(D.toggleFolder(agents, "z", "Docs")).toBe(agents);
  });

  it("suit le renommage d'un dossier", () => {
    const agents = [agent("a", ["Docs", "Code"]), agent("b"), agent("c", ["Code"])];
    const renamed = D.renameInSelections(agents, "docs", "Papiers");
    expect(renamed[0].folders).toEqual(["Papiers", "Code"]);
    expect(renamed[1]).toBe(agents[1]);
    expect(renamed[2]).toBe(agents[2]);
    expect(D.renameInSelections(agents, "Docs", "Docs")).toBe(agents);
  });
});

describe("libellés", () => {
  it("dit le droit, le dossier de travail et l'erreur du moteur", () => {
    expect(D.rightLabel(false)).toBe("lecture seule");
    expect(D.rightLabel(true)).toBe("lecture et écriture");
    expect(D.workdirLabel(null)).toBe("espace-agents, dans le dossier du projet");
    expect(D.workdirLabel(undefined)).toBe("espace-agents, dans le dossier du projet");
    expect(D.workdirLabel("/maison/Travail")).toBe("/maison/Travail");
    expect(D.errorText(new Error("400 « / » : tout le PC ne peut pas être partagé"))).toBe(
      "« / » : tout le PC ne peut pas être partagé",
    );
    expect(D.errorText(new Error("réseau coupé"))).toBe("réseau coupé");
    expect(D.errorText(new Error("code 400 refusé"))).toBe("code 400 refusé");
    expect(D.errorText("autre")).toBe("autre");
  });
});
