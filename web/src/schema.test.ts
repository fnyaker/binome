import { LoroDoc, LoroMap, LoroText } from "loro-crdt";
import { describe, expect, it } from "vitest";

import * as S from "./schema";

function project() {
  const doc = new LoroDoc();
  const root = doc.getMap("canvases").setContainer(S.ROOT_CANVAS, new LoroMap());
  root.set("name", "Canevas principal");
  root.set("parent", null);
  doc.commit();
  return doc;
}

const json = (doc: LoroDoc) => doc.toJSON() as S.ProjectJSON;

describe("identifiants", () => {
  it("fait 12 caractères hexadécimaux et ne se répète pas", () => {
    const ids = new Set(Array.from({ length: 200 }, S.newId));
    expect(ids.size).toBe(200);
    for (const id of ids) expect(id).toMatch(/^[0-9a-f]{12}$/);
  });
});

describe("notes et éléments", () => {
  it("crée une note avec sa taille par défaut et son texte", () => {
    const doc = project();
    const id = S.createNote(doc, S.ROOT_CANVAS, 10, 20, "Hypothèse");
    doc.commit();
    expect(json(doc).elements[id]).toEqual({
      canvas: "root", kind: "note", x: 10, y: 20, w: 220, h: 140, text: "Hypothèse",
    });
  });

  it("crée une note vide sans texte", () => {
    const doc = project();
    const id = S.createNote(doc, S.ROOT_CANVAS, 0, 0);
    expect(json(doc).elements[id].text).toBe("");
    expect(S.childText(doc, "elements", id, "text")).toBeInstanceOf(LoroText);
  });

  it("arrondit les positions au pixel", () => {
    const doc = project();
    const id = S.createNote(doc, S.ROOT_CANVAS, 0, 0);
    S.moveElement(doc, id, 10.4, 20.6);
    expect(json(doc).elements[id]).toMatchObject({ x: 10, y: 21 });
  });

  it("borne la taille minimale d'un élément", () => {
    const doc = project();
    const id = S.createNote(doc, S.ROOT_CANVAS, 0, 0);
    S.resizeElement(doc, id, 50, 10);
    expect(json(doc).elements[id]).toMatchObject({ w: 120, h: 60 });
    S.resizeElement(doc, id, 300.7, 200.2);
    expect(json(doc).elements[id]).toMatchObject({ w: 301, h: 200 });
  });

  it("supprime un élément", () => {
    const doc = project();
    const id = S.createNote(doc, S.ROOT_CANVAS, 0, 0);
    S.deleteElement(doc, id);
    expect(json(doc).elements[id]).toBeUndefined();
  });

  it("refuse un élément inconnu", () => {
    const doc = project();
    expect(() => S.moveElement(doc, "absent", 0, 0)).toThrow("elements/absent introuvable");
    expect(() => S.childText(doc, "elements", "absent", "text")).toThrow();
  });

  it("refuse un champ qui n'est pas un texte", () => {
    const doc = project();
    const id = S.createNote(doc, S.ROOT_CANVAS, 0, 0);
    expect(() => S.childText(doc, "elements", id, "kind")).toThrow("n'est pas un texte");
  });
});

describe("sous-canevas", () => {
  it("crée le canevas et son portail, reliés", () => {
    const doc = project();
    const { canvasId, portal } = S.createSubcanvas(doc, S.ROOT_CANVAS, "Détails", 5, 6);
    const p = json(doc);
    expect(p.canvases[canvasId]).toEqual({ name: "Détails", parent: "root" });
    expect(p.elements[portal]).toMatchObject({
      canvas: "root", kind: "portal", target: canvasId, text: "Détails", x: 5, y: 6, w: 220, h: 130,
    });
  });

  it("renomme un canevas", () => {
    const doc = project();
    const { canvasId } = S.createSubcanvas(doc, S.ROOT_CANVAS, "A", 0, 0);
    S.renameCanvas(doc, canvasId, "B");
    expect(json(doc).canvases[canvasId].name).toBe("B");
  });

  it("donne le chemin depuis le canevas principal", () => {
    const doc = project();
    const a = S.createSubcanvas(doc, S.ROOT_CANVAS, "A", 0, 0).canvasId;
    const b = S.createSubcanvas(doc, a, "B", 0, 0).canvasId;
    expect(S.canvasPath(json(doc), b)).toEqual(["root", a, b]);
    expect(S.canvasPath(json(doc), "root")).toEqual(["root"]);
    expect(S.canvasPath(json(doc), "absent")).toEqual([]);
  });

  it("ne boucle pas sur un cycle de parents", () => {
    const p = S.emptyProject();
    p.canvases = { a: { name: "a", parent: "b" }, b: { name: "b", parent: "a" } };
    expect(S.canvasPath(p, "a")).toEqual(["b", "a"]);
  });
});

describe("sections et documents", () => {
  it("crée, renomme et ordonne une section", () => {
    const doc = project();
    const id = S.createSection(doc, "Notes", 3);
    S.renameSection(doc, id, "Lectures");
    expect(json(doc).sections[id]).toEqual({ name: "Lectures", order: 3 });
  });

  it("crée un document vide dans sa section, puis le titre et le supprime", () => {
    const doc = project();
    const s = S.createSection(doc, "Notes", 0);
    const d = S.createDocument(doc, s, "Sans titre");
    expect(json(doc).documents[d]).toMatchObject({ title: "Sans titre", section: s, body: "" });
    expect(typeof json(doc).documents[d].order).toBe("number");
    S.setDocumentTitle(doc, d, "Questions");
    S.childText(doc, "documents", d, "body").update("1. Pourquoi ?");
    expect(json(doc).documents[d]).toMatchObject({ title: "Questions", body: "1. Pourquoi ?" });
    S.deleteDocument(doc, d);
    expect(json(doc).documents[d]).toBeUndefined();
  });

  it("renomme le projet", () => {
    const doc = project();
    S.renameProject(doc, "Calcul quantique");
    expect(json(doc).meta.name).toBe("Calcul quantique");
  });
});

describe("projet vide", () => {
  it("a toutes les racines du schéma", () => {
    expect(S.emptyProject()).toEqual({
      meta: { name: "", schema: 1 }, sections: {}, documents: {}, canvases: {}, elements: {},
    });
  });
});

describe("suppressions", () => {
  it("supprime une section avec ses documents, pas les autres", () => {
    const doc = project();
    const a = S.createSection(doc, "A", 1);
    const b = S.createSection(doc, "B", 2);
    const da = S.createDocument(doc, a, "dans A");
    const db = S.createDocument(doc, b, "dans B");
    S.deleteSection(doc, a);
    const p = json(doc);
    expect(Object.keys(p.sections)).toEqual([b]);
    expect(p.documents[da]).toBeUndefined();
    expect(p.documents[db].title).toBe("dans B");
  });

  it("supprime un sous-canevas, ses descendants, leurs éléments et son portail", () => {
    const doc = project();
    const keep = S.createNote(doc, S.ROOT_CANVAS, 0, 0, "reste");
    const { canvasId: sub, portal } = S.createSubcanvas(doc, S.ROOT_CANVAS, "Sous", 0, 0);
    const inSub = S.createNote(doc, sub, 0, 0, "dans sous");
    const { canvasId: deep, portal: deepPortal } = S.createSubcanvas(doc, sub, "Profond", 0, 0);
    const inDeep = S.createNote(doc, deep, 0, 0, "dans profond");
    const other = S.createSubcanvas(doc, S.ROOT_CANVAS, "Autre", 0, 0);
    S.deleteCanvas(doc, sub);
    const p = json(doc);
    expect(Object.keys(p.canvases).sort()).toEqual([S.ROOT_CANVAS, other.canvasId].sort());
    for (const id of [portal, inSub, deepPortal, inDeep]) expect(p.elements[id]).toBeUndefined();
    expect(p.elements[keep].text).toBe("reste");
    expect(p.elements[other.portal]).toBeDefined();
  });

  it("supporte des parents absents ou en boucle", () => {
    const doc = project();
    const canvases = doc.getMap("canvases");
    const orphan = canvases.setContainer("orphelin", new LoroMap());
    orphan.set("name", "Orphelin");
    orphan.set("parent", "fantome");
    const a = canvases.setContainer("a", new LoroMap());
    a.set("parent", "b");
    const b = canvases.setContainer("b", new LoroMap());
    b.set("parent", "a");
    const { canvasId } = S.createSubcanvas(doc, S.ROOT_CANVAS, "Sous", 0, 0);
    S.deleteCanvas(doc, canvasId);
    expect(Object.keys(json(doc).canvases).sort()).toEqual(["a", "b", "orphelin", S.ROOT_CANVAS].sort());
  });

  it("ne supprime jamais le canevas principal", () => {
    const doc = project();
    const n = S.createNote(doc, S.ROOT_CANVAS, 0, 0, "x");
    expect(() => S.deleteCanvas(doc, S.ROOT_CANVAS)).toThrow("principal");
    expect(json(doc).elements[n]).toBeDefined();
  });

  it("supprimer un portail supprime son sous-canevas", () => {
    const doc = project();
    const { canvasId, portal } = S.createSubcanvas(doc, S.ROOT_CANVAS, "Sous", 0, 0);
    S.removeElement(doc, portal);
    expect(json(doc).canvases[canvasId]).toBeUndefined();
    const n = S.createNote(doc, S.ROOT_CANVAS, 0, 0, "note");
    S.removeElement(doc, n);
    expect(json(doc).elements[n]).toBeUndefined();
  });
});

describe("observations", () => {
  it("se lisent dans le projet et l'humain les retire", () => {
    const doc = project();
    const n = S.createNote(doc, S.ROOT_CANVAS, 0, 0, "observée");
    const o = doc.getMap("observations").setContainer("o1", new LoroMap());
    o.set("agent", "a1");
    o.set("agentName", "Assistant");
    o.set("element", n);
    o.set("action", "notifier");
    doc.commit();
    expect(json(doc).observations?.o1).toEqual({ agent: "a1", agentName: "Assistant", element: n, action: "notifier" });
    S.removeObservation(doc, "o1");
    doc.commit();
    expect(json(doc).observations).toEqual({});
    // Une observation déjà retirée (par l'agent, dans un autre onglet) ne gêne pas.
    expect(() => S.removeObservation(doc, "o1")).not.toThrow();
  });
});

describe("cartes", () => {
  it("crée une carte vide, comme le moteur", () => {
    const doc = project();
    const id = S.createCarte(doc, S.ROOT_CANVAS, 10, 20);
    doc.commit();
    expect(json(doc).elements[id]).toEqual({
      canvas: "root", kind: "carte", x: 10, y: 20, w: 360, h: 240, text: "Carte",
      html: "", css: "", js: "", manifeste: {}, etat: {},
    });
    for (const champ of ["html", "css", "js"]) expect(S.childText(doc, "elements", id, champ)).toBeInstanceOf(LoroText);
  });

  it("écrit et retire une clé de l'état", () => {
    const doc = project();
    const id = S.createCarte(doc, S.ROOT_CANVAS, 0, 0, "Compteur");
    S.ecrireEtatCarte(doc, id, "n", { a: [1] });
    expect(json(doc).elements[id].etat).toEqual({ n: { a: [1] } });
    S.ecrireEtatCarte(doc, id, "autre", 2);
    expect(json(doc).elements[id].etat).toStrictEqual({ n: { a: [1] }, autre: 2 });
    S.ecrireEtatCarte(doc, id, "n", null);
    S.ecrireEtatCarte(doc, id, "autre", undefined);
    expect(json(doc).elements[id].etat).toStrictEqual({});
    expect(json(doc).elements[id].text).toBe("Compteur");
  });

  it("l'état est recréé s'il manque", () => {
    const doc = project();
    const id = S.createCarte(doc, S.ROOT_CANVAS, 0, 0);
    (doc.getMap("elements").get(id) as LoroMap).delete("etat");
    S.ecrireEtatCarte(doc, id, "n", 1);
    expect(json(doc).elements[id].etat).toEqual({ n: 1 });
  });

  it("applique le code et le manifeste en une fois", () => {
    const doc = project();
    const id = S.createCarte(doc, S.ROOT_CANVAS, 0, 0);
    S.appliquerCode(doc, id, { html: "<p>1</p>", css: "p {}", js: "go()" }, { lit: ["n1"] });
    const e = json(doc).elements[id];
    expect([e.html, e.css, e.js, e.manifeste]).toEqual(["<p>1</p>", "p {}", "go()", { lit: ["n1"] }]);
  });

  it("remplace le manifeste sans toucher au code", () => {
    const doc = project();
    const id = S.createCarte(doc, S.ROOT_CANVAS, 0, 0);
    S.appliquerCode(doc, id, { html: "<p>1</p>", css: "", js: "" }, { lit: ["n1"] });
    S.remplacerManifeste(doc, id, { backend: { hublot: {} } });
    expect(json(doc).elements[id]).toMatchObject({ html: "<p>1</p>", manifeste: { backend: { hublot: {} } } });
  });

  it("le module Rust n'est là que si on en écrit un, et se copie avec la carte", () => {
    const doc = project();
    const id = S.createCarte(doc, S.ROOT_CANVAS, 0, 0);
    const code = { html: "", css: "", js: "" };
    S.appliquerCode(doc, id, code, {});
    S.appliquerCode(doc, id, { ...code, rust: "" }, {});
    expect(json(doc).elements[id]).not.toHaveProperty("rust");
    S.appliquerCode(doc, id, { ...code, rust: "fn a() {}" }, {});
    expect(json(doc).elements[id].rust).toBe("fn a() {}");
    const texte = (e: string) => (doc.getMap("elements").get(e) as LoroMap).get("rust") as LoroText;
    const avant = texte(id).id;
    const [copie] = S.coller(doc, "root", S.copier(json(doc), [id]), 0, 0);
    // Un vrai texte partagé, qui reste le même d'une version à l'autre.
    expect(texte(copie)).toBeInstanceOf(LoroText);
    S.appliquerCode(doc, id, { ...code, rust: "fn b() {}" }, {});
    expect(texte(id).id).toBe(avant);
    expect(json(doc).elements[id].rust).toBe("fn b() {}");
    expect(json(doc).elements[copie].rust).toBe("fn a() {}");
    S.appliquerCode(doc, id, code, {});
    expect(json(doc).elements[id].rust).toBe("");
  });

  it("le back-end n'est là que si on en écrit un, et se copie sans ses droits", () => {
    const doc = project();
    const id = S.createCarte(doc, S.ROOT_CANVAS, 0, 0);
    const code = { html: "", css: "", js: "" };
    S.appliquerCode(doc, id, { ...code, backend: "" }, {});
    expect(json(doc).elements[id]).not.toHaveProperty("backend");
    S.appliquerCode(doc, id, { ...code, backend: "import binome" }, {});
    const e = doc.getMap("elements").get(id) as LoroMap;
    expect(e.get("backend")).toBeInstanceOf(LoroText);
    e.set("backendAccorde", ["reseau"]);
    e.set("backendRefuse", ["projet:lire"]);
    const [copie] = S.coller(doc, "root", S.copier(json(doc), [id]), 0, 0);
    const vue = json(doc).elements[copie];
    expect(vue.backend).toBe("import binome");
    expect(vue).not.toHaveProperty("backendAccorde");
    expect(vue).not.toHaveProperty("backendRefuse");
    expect((doc.getMap("elements").get(copie) as LoroMap).get("backend")).toBeInstanceOf(LoroText);
    S.appliquerCode(doc, id, code, {});
    expect(json(doc).elements[id].backend).toBe("");
  });

  it("l'humain choisit le fichier d'une carte Fichier", () => {
    const doc = project();
    const id = S.createCarte(doc, S.ROOT_CANVAS, 0, 0);
    const autre = S.createCarte(doc, S.ROOT_CANVAS, 0, 0);
    S.choisirFichier(doc, id, "a.pdf", "a.pdf");
    expect(json(doc).elements[id]).toMatchObject({ parametres: { chemin: "a.pdf" }, text: "a.pdf" });
    (doc.getMap("elements").get(id) as LoroMap).set("parametres", { chemin: "a.pdf", garde: 1 });
    S.choisirFichier(doc, id, "b.md", null);
    expect(json(doc).elements[id]).toMatchObject({ parametres: { chemin: "b.md", garde: 1 }, text: "a.pdf" });
    expect(json(doc).elements[autre].parametres).toBeUndefined();
  });

  it("l'humain accorde le réseau", () => {
    const doc = project();
    const id = S.createCarte(doc, S.ROOT_CANVAS, 0, 0);
    (doc.getMap("elements").get(id) as LoroMap).set("reseauRefuse", ["https://a.fr"]);
    S.accorderReseau(doc, id, ["https://a.fr"]);
    const e = json(doc).elements[id];
    expect(e.reseauAccorde).toEqual(["https://a.fr"]);
    expect(e.reseauRefuse).toBeUndefined();
  });

  it("règle le réseau des cartes d'un canevas, ou le laisse hériter", () => {
    const doc = project();
    S.setCardNetwork(doc, S.ROOT_CANVAS, "all");
    expect(json(doc).canvases.root.cardNetwork).toBe("all");
    S.setCardNetwork(doc, S.ROOT_CANVAS, null);
    expect(json(doc).canvases.root.cardNetwork).toBeUndefined();
  });
});

describe("ordre et copie", () => {
  it("met des éléments devant ou derrière les autres de leur canevas", () => {
    const doc = project();
    const [a, b, c] = ["a", "b", "c"].map((t) => S.createNote(doc, "root", 0, 0, t));
    const ailleurs = S.createNote(doc, "autre", 0, 0, "d");
    const z = (...ids: string[]) => ids.map((id) => json(doc).elements[id].z);
    S.empiler(doc, [ailleurs], true);
    S.empiler(doc, [ailleurs], true);
    expect(z(ailleurs, a)).toEqual([1, undefined]);
    S.empiler(doc, [a], true);
    S.empiler(doc, [b], true);
    expect(z(a, b, c)).toEqual([1, 2, undefined]);
    // L'ordre entre eux reste ; un id disparu est ignoré.
    S.empiler(doc, [b, a, "absent"], true);
    expect(z(a, b)).toEqual([1, 2]);
    S.empiler(doc, [b, a], false);
    expect(z(a, b, c)).toEqual([-2, -1, undefined]);
    S.empiler(doc, [c], false);
    expect(z(c)).toEqual([-3]);
    S.empiler(doc, [], true);
    expect(z(a, b, c)).toEqual([-2, -1, -3]);
  });

  it("copie une carte avec son code et son état, sans les accords donnés à l'original", () => {
    const doc = project();
    const id = S.createCarte(doc, "root", 10, 20, "Météo");
    S.appliquerCode(doc, id, { html: "<p>", css: "p{}", js: "1" }, { reseau: ["https://a.fr"] });
    S.ecrireEtatCarte(doc, id, "n", 3);
    S.accorderReseau(doc, id, ["https://a.fr"]);
    const e = doc.getMap("elements").get(id) as LoroMap;
    e.set("createur", "a1");
    e.set("reseauRefuse", []);
    e.set("fichiersConfies", ["a.csv"]);
    e.set("modele", { id: "m" });
    const [copie] = S.coller(doc, "root", S.copier(json(doc), [id, "absent"]), 5, -5);
    expect(json(doc).elements[copie]).toEqual({
      canvas: "root", kind: "carte", x: 15, y: 15, w: 360, h: 240, text: "Météo",
      html: "<p>", css: "p{}", js: "1", manifeste: { reseau: ["https://a.fr"] }, etat: { n: 3 }, modele: { id: "m" },
    });
    // La copie vit sa vie : ses textes et son état se modifient.
    for (const cle of ["text", "html", "css", "js"] as const) S.childText(doc, "elements", copie, cle).update("2");
    expect(json(doc).elements[copie]).toMatchObject({ text: "2", html: "2", css: "2", js: "2" });
    // Deux humains qui y écrivent en même temps ne s'effacent pas.
    expect((doc.getMap("elements").get(copie) as LoroMap).get("etat")).toBeInstanceOf(LoroMap);
    S.ecrireEtatCarte(doc, copie, "n", 4);
    expect(json(doc).elements[id]).toMatchObject({ text: "Météo", js: "1", etat: { n: 3 } });
  });

  it("copie un portail dont le sous-canevas a disparu, sans garder le lien", () => {
    const doc = project();
    const { canvasId, portal } = S.createSubcanvas(doc, "root", "Détails", 0, 0);
    doc.getMap("canvases").delete(canvasId);
    const [copie] = S.coller(doc, "root", S.copier(json(doc), [portal]));
    expect(json(doc).elements[copie].target).toBeUndefined();
  });

  it("copie un sous-canevas avec tout son contenu", () => {
    const doc = project();
    const { canvasId, portal } = S.createSubcanvas(doc, "root", "Détails", 0, 0);
    S.createNote(doc, canvasId, 7, 8, "dedans");
    const fond = S.createSubcanvas(doc, canvasId, "Fond", 0, 0);
    S.createNote(doc, fond.canvasId, 1, 2, "au fond");
    S.setCardNetwork(doc, canvasId, "all");
    S.setCardNetwork(doc, fond.canvasId, "none");
    const [copie] = S.coller(doc, "root", S.copier(json(doc), [portal]), 300);
    const p = json(doc);
    const cible = p.elements[copie].target!;
    expect(cible).not.toBe(canvasId);
    expect(p.elements[copie]).toMatchObject({ x: 300, y: 0, text: "Détails", kind: "portal" });
    expect(p.canvases[cible]).toEqual({ name: "Détails", parent: "root" });
    const dedans = Object.values(p.elements).filter((e) => e.canvas === cible);
    expect(dedans.map((e) => e.text).sort()).toEqual(["Fond", "dedans"].sort());
    expect(dedans.find((e) => e.text === "dedans")).toMatchObject({ x: 7, y: 8 });
    const auFond = dedans.find((e) => e.target)!.target!;
    expect(p.canvases[auFond]).toEqual({ name: "Fond", parent: cible, cardNetwork: "none" });
    expect(Object.values(p.elements).filter((e) => e.canvas === auFond).map((e) => e.text)).toEqual(["au fond"]);
  });
});

describe("les cadres dans les gestes communs", () => {
  const cadreA = (doc: LoroDoc, x: number, canevas = "root") => S.createElement(doc, canevas, "cadre", x, 0, 400, 400, "C");

  it("un élément créé dedans y entre", () => {
    const doc = project();
    const c = cadreA(doc, 0);
    const [n, k, { portal }] = [S.createNote(doc, "root", 10, 10), S.createCarte(doc, "root", 10, 10), S.createSubcanvas(doc, "root", "S", 10, 60)];
    const p = json(doc).elements;
    expect([n, k, portal].map((id) => p[id].cadre)).toEqual([c, c, c]);
    expect("cadre" in p[c]).toBe(false);
  });

  it("copié, un cadre vient avec son contenu, qui va dans la copie", () => {
    const doc = project();
    const c = cadreA(doc, 0);
    const n = S.createNote(doc, "root", 10, 10, "dedans");
    const dehors = S.createNote(doc, "root", 900, 0, "dehors");
    const copies = S.copier(json(doc), [c, dehors]);
    expect(copies.map((x) => x.id)).toEqual([c, n, dehors]);
    const [c2, n2, d2] = S.coller(doc, "root", copies, 5000);
    const p = json(doc).elements;
    expect(p[n2]).toMatchObject({ x: 5010, text: "dedans", cadre: c2 });
    expect("cadre" in p[d2]).toBe(false);
    expect(p[n].cadre).toBe(c);
  });

  it("copiée sans son cadre, une carte va dans celui où elle tombe, ou aucun", () => {
    const doc = project();
    cadreA(doc, 0);
    const autre = cadreA(doc, 1000);
    const n = S.createNote(doc, "root", 10, 10);
    const copies = S.copier(json(doc), [n]);
    const [la] = S.coller(doc, "root", copies, 1000);
    const [nulle] = S.coller(doc, "root", copies, 5000);
    // Copiées par une version d'avant : sans id.
    const [ancienne] = S.coller(doc, "root", [{ element: { ...copies[0].element, cadre: undefined } }], 5000);
    const p = json(doc).elements;
    expect(p[la].cadre).toBe(autre);
    expect("cadre" in p[nulle] || "cadre" in p[ancienne]).toBe(false);
  });

  it("un sous-canevas copié garde ses cadres, et ce qui est posé dessus sans y être", () => {
    const doc = project();
    const { canvasId, portal } = S.createSubcanvas(doc, "root", "S", 0, 0);
    S.createNote(doc, canvasId, 10, 10, "dessus");
    cadreA(doc, 0, canvasId);
    S.createNote(doc, canvasId, 20, 20, "dedans");
    const [copie] = S.coller(doc, "root", S.copier(json(doc), [portal]));
    const p = json(doc);
    const la = Object.entries(p.elements).filter(([, e]) => e.canvas === p.elements[copie].target);
    const id = la.find(([, e]) => e.kind === "cadre")![0];
    expect(la.map(([, e]) => [e.text, e.cadre])).toEqual(expect.arrayContaining([["C", undefined], ["dessus", undefined], ["dedans", id]]));
    expect(la).toHaveLength(3);
  });

  it("les cadres s'empilent entre eux", () => {
    const doc = project();
    const [a, b] = [cadreA(doc, 0), cadreA(doc, 10)];
    const [n, m] = [S.createNote(doc, "root", 900, 0), S.createNote(doc, "root", 900, 0)];
    S.empiler(doc, [n], true);
    S.empiler(doc, [a, m], true);
    const z = (id: string) => json(doc).elements[id].z;
    expect([z(a), z(b), z(n), z(m)]).toEqual([1, undefined, 1, 2]);
    S.empiler(doc, [a], false);
    expect(z(a)).toBe(-1);
  });

  it("effacé seul, un cadre rend ses cartes au canevas", () => {
    const doc = project();
    const c = cadreA(doc, 0);
    const n = S.createNote(doc, "root", 10, 10);
    S.removeElement(doc, c);
    expect(Object.keys(json(doc).elements)).toEqual([n]);
  });
});

describe("sousCanevas et contenuDe", () => {
  const doc = project();
  const [b, a] = ["Étape 10", "Étape 2"].map((n) => S.createSubcanvas(doc, S.ROOT_CANVAS, n, 0, 0).canvasId);
  const [d, c] = ["Zinc", "Zinc"].map((n) => S.createSubcanvas(doc, a, n, 0, 0).canvasId).sort().reverse();
  S.createNote(doc, c, 0, 0);
  const p = () => doc.toJSON() as S.ProjectJSON;

  it("rangent les sous-canevas par nom, toujours dans le même ordre", () => {
    expect(S.sousCanevas(p(), S.ROOT_CANVAS).map(([id]) => id)).toEqual([a, b]);
    // À nom égal, par id, quel que soit l'ordre du document.
    const q = p();
    expect(S.sousCanevas(q, a).map(([id]) => id)).toEqual([c, d]);
    q.canvases = Object.fromEntries(Object.entries(q.canvases).reverse());
    expect(S.sousCanevas(q, a).map(([id]) => id)).toEqual([c, d]);
    expect(S.sousCanevas(q, a)[0][1].name).toBe("Zinc");
  });

  it("comptent les éléments d'un canevas, sous-canevas compris", () => {
    expect([S.ROOT_CANVAS, a, b, c].map((id) => S.contenuDe(p(), id))).toEqual([5, 3, 0, 1]);
  });
});

describe("la mémoire du projet", () => {
  const note = { titre: "Port", texte: "Le 8080.", auteur: "Ada", quand: "2026-12-26T10:00:00Z", epingle: false };
  it("écrit, corrige, oublie et remet une note", () => {
    const doc = new LoroDoc();
    const lue = () => (doc.toJSON() as S.ProjectJSON).memoire;
    S.ecrireNote(doc, "a", note);
    S.ecrireNote(doc, "b", { ...note, titre: "Autre" });
    expect(lue()).toEqual({ a: note, b: { ...note, titre: "Autre" } });
    const contenant = doc.getMap("memoire").get("a") as LoroMap;
    S.ecrireNote(doc, "a", { ...note, texte: "Le 9090.", epingle: true });
    expect(lue()!.a).toEqual({ ...note, texte: "Le 9090.", epingle: true });
    // La même note, corrigée sur place : deux corrections à la fois se fusionnent.
    expect((doc.getMap("memoire").get("a") as LoroMap).id).toBe(contenant.id);
    S.oublierNote(doc, "a");
    expect(Object.keys(lue()!)).toEqual(["b"]);
    S.ecrireNote(doc, "a", note);
    expect(lue()!.a).toEqual(note);
  });
});
