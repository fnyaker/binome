import { LoroDoc, LoroMap } from "loro-crdt";
import { beforeEach, describe, expect, it } from "vitest";

import type { ProjectJSON } from "../schema";
import * as E from "./ecrire";
import { type Fiche, depart, fluxDe, fluxNeuf } from "./modele";

let doc: LoroDoc;
let id: string;
const lire = (): Fiche => fluxDe(doc.toJSON() as ProjectJSON, id)!;
const nomme = (nom: string) => lire().noeuds.find((n) => n.nom === nom)!;

beforeEach(() => {
  doc = new LoroDoc();
  id = E.creerFlux(doc, { ...fluxNeuf("Mien", "Zoé"), description: "Pour voir" });
});

describe("écrire un flux", () => {
  it("le crée avec ses propres ids", () => {
    const f = lire();
    expect([f.nom, f.description, f.actif, f.aValider]).toEqual(["Mien", "Pour voir", true, false]);
    expect(f.noeuds.map((n) => [n.sorte, n.nom, n.x, n.y])).toEqual([["depart", "Départ", 0, 0], ["agent", "Travail", 300, 0]]);
    expect(f.noeuds[1].params).toEqual({ agent: "Zoé", consigne: "{{ entree.demande }}" });
    expect(f.liens).toEqual([{ id: f.liens[0].id, de: f.noeuds[0].id, sortie: "sortie", vers: f.noeuds[1].id }]);
    const autre = E.creerFlux(doc, fluxNeuf("Mien", "Zoé"));
    const ids = fluxDe(doc.toJSON() as ProjectJSON, autre)!.noeuds.map((n) => n.id);
    expect(ids).not.toContain(f.noeuds[0].id);
    expect(ids).not.toContain("depart");
  });

  it("le nomme, l'éteint et le supprime", () => {
    E.reglerFlux(doc, id, "nom", "Autre");
    E.reglerFlux(doc, id, "actif", false);
    expect([lire().nom, lire().actif]).toEqual(["Autre", false]);
    E.supprimerFlux(doc, id);
    expect(lire()).toBeNull();
    expect(() => E.reglerFlux(doc, id, "nom", "x")).toThrow("Ce flux n'existe plus.");
  });

  it("ajoute une étape, seule ou reliée, et la déplace", () => {
    const seule = E.ajouterEtape(doc, id, { sorte: "script", nom: "Seul", params: { langage: "shell" }, x: 10.4, y: 5.6 });
    expect(nomme("Seul")).toEqual({ id: seule, sorte: "script", nom: "Seul", x: 10, y: 6, params: { langage: "shell" } });
    expect(lire().liens).toHaveLength(1);
    const suite = E.ajouterEtape(doc, id, { sorte: "resultat", nom: "Fin", params: {}, x: 0, y: 0 }, { de: seule, sortie: "erreur" });
    expect(lire().liens.find((l) => l.vers === suite)).toMatchObject({ de: seule, sortie: "erreur" });
    E.deplacerEtape(doc, id, seule, { x: 1.6, y: -2.2 });
    expect(nomme("Seul")).toMatchObject({ x: 2, y: -2 });
    E.ranger(doc, id, { [seule]: [7, 8], partie: [1, 1] });
    expect(nomme("Seul")).toMatchObject({ x: 7, y: 8 });
  });

  it("confie les étapes sans agent, et elles seules", () => {
    const { id: agent } = nomme("Travail");
    const seule = E.ajouterEtape(doc, id, { sorte: "agent", nom: "Seule", params: { consigne: "Va" }, x: 0, y: 0 });
    E.confierEtapes(doc, lire(), ["Zoé", "Max"], "Max");
    expect(nomme("Travail").params.agent).toBe("Zoé");
    expect(nomme("Seule")).toMatchObject({ id: seule, params: { consigne: "Va", agent: "Max" } });
    // Zoé est partie : son étape change de mains.
    E.confierEtapes(doc, lire(), ["Max"], "Max");
    expect(lire().noeuds.find((n) => n.id === agent)!.params.agent).toBe("Max");
  });

  it("règle une étape ; vide, un réglage s'en va", () => {
    const { id: agent } = nomme("Travail");
    E.reglerEtape(doc, id, agent, { neuf: true, delai: 0, consigne: "Va", agent: "" });
    expect(nomme("Travail").params).toEqual({ neuf: true, delai: 0, consigne: "Va" });
    E.reglerEtape(doc, id, agent, { neuf: false, delai: undefined, consigne: null });
    expect(nomme("Travail").params).toEqual({});
    E.reglerEtape(doc, id, "partie", { a: 1 });
    expect(lire().noeuds).toHaveLength(2);
  });

  it("relie une seule fois et délie", () => {
    const [d, a] = lire().noeuds;
    E.relier(doc, id, d.id, "sortie", a.id);
    expect(lire().liens).toHaveLength(1);
    E.relier(doc, id, a.id, "sortie", a.id);
    E.relier(doc, id, a.id, "erreur", a.id);
    expect(lire().liens).toHaveLength(3);
    E.delier(doc, id, lire().liens.find((l) => l.sortie === "erreur")!.id);
    expect(lire().liens.map((l) => l.de).sort()).toEqual([a.id, d.id].sort());
  });

  it("retire une étape avec ses liens, d'où qu'ils viennent", () => {
    const [d, a] = lire().noeuds;
    const fin = E.ajouterEtape(doc, id, { sorte: "resultat", nom: "Fin", params: {}, x: 900, y: 0 }, { de: a.id, sortie: "sortie" });
    E.relier(doc, id, d.id, "sortie", fin);
    E.supprimerEtape(doc, id, a.id);
    expect(lire().noeuds.map((n) => n.nom)).toEqual(["Départ", "Fin"]);
    const json = doc.toJSON() as ProjectJSON;
    expect(Object.values(json.flux![id].liens!)).toEqual([{ de: d.id, sortie: "sortie", vers: fin }]);
  });

  it("renomme une étape et ce qui la cite, sauf le code", () => {
    const { id: agent } = nomme("Travail");
    const citer = "{{ travail.sortie }}";
    E.ajouterEtape(doc, id, { sorte: "script", nom: "S", params: { code: citer, entree: citer }, x: 0, y: 0 });
    E.renommerEtape(doc, id, agent, "Écriture");
    expect(nomme("S").params).toEqual({ code: citer, entree: "{{ ecriture.sortie }}" });
    expect(nomme("Écriture").params.consigne).toBe("{{ entree.demande }}");
    // Le temps d'effacer le nom, les citations attendent.
    E.renommerEtape(doc, id, agent, " ");
    E.renommerEtape(doc, id, agent, "Autre");
    expect(nomme("S").params.entree).toBe("{{ ecriture.sortie }}");
    E.renommerEtape(doc, id, "partie", "x");
    expect(lire().noeuds).toHaveLength(3);
  });

  it("ne réécrit pas ce qui ne change pas", () => {
    const { id: agent } = nomme("Travail");
    doc.commit();
    const avant = doc.opCount();
    E.renommerEtape(doc, id, agent, "Labeur");
    doc.commit();
    expect(doc.opCount()).toBe(avant + 1);
  });

  it("un flux écrit ailleurs sans étape ni lien se complète", () => {
    doc.getMap("flux").setContainer("nu", new LoroMap());
    const x = E.ajouterEtape(doc, "nu", { sorte: "script", nom: "S", params: {}, x: 0, y: 0 });
    E.relier(doc, "nu", x, "sortie", x);
    expect(fluxDe(doc.toJSON() as ProjectJSON, "nu")!.liens).toHaveLength(1);
  });
});

it("écrit ce que l'interface tient déjà, sans ses marques", () => {
  // Une valeur lue dans l'état de la page porte un symbole, que Loro refuse.
  const lue = { nom: "sujet", [Symbol("marque")]: 1 };
  const d2 = new LoroDoc();
  const id = E.creerFlux(d2, { ...fluxNeuf("A", "Zoé"), noeuds: [{ id: "d", sorte: "depart", nom: "Départ", x: 0, y: 0, params: { champs: [lue] } }], liens: [] });
  const d = depart(fluxDe(d2.toJSON() as never, id)!)!;
  expect(d.params).toEqual({ champs: [{ nom: "sujet" }] });
  E.reglerEtape(d2, id, d.id, { champs: [lue, lue] });
  expect(depart(fluxDe(d2.toJSON() as never, id)!)!.params).toEqual({ champs: [{ nom: "sujet" }, { nom: "sujet" }] });
});
