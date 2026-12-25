import { describe, expect, it } from "vitest";

import { type ElementEchange, dire, libelleSujet, liensDe, sujetsDuProjet } from "./echanges";

const carte = (text: string, canvas: string, manifeste: unknown): ElementEchange => ({ kind: "carte", text, canvas, manifeste });
const elements: Record<string, ElementEchange> = {
  b: carte("Brochage", "root", { publie: { "projet/brochage": "table", local: { type: "object" } } }),
  a: carte("Copie", "sous", { ecoute: { "projet/brochage": "table" }, publie: ["projet/clic"] }),
  c: carte("Autre", "sous", { ecoute: ["local", "projet/clic", 3] }),
  d: carte("Voisine", "root", { ecoute: ["local"], publie: { local: null } }),
  n: { kind: "note", text: "note", canvas: "root", manifeste: { publie: ["projet/note"] } },
  v: { kind: "carte", canvas: "root" },
  w: { kind: "carte", canvas: "root", manifeste: { publie: 4, ecoute: null } },
};

describe("sujetsDuProjet", () => {
  it("rassemble les sujets des cartes, triés, avec leur type et qui les publie ou les écoute", () => {
    expect(sujetsDuProjet(elements)).toEqual([
      { sujet: "local", type: "", publie: ["Brochage", "Voisine"], ecoute: ["Autre", "Voisine"] },
      { sujet: "projet/brochage", type: "table", publie: ["Brochage"], ecoute: ["Copie"] },
      { sujet: "projet/clic", type: "", publie: ["Copie"], ecoute: ["Autre"] },
    ]);
  });

  it("une carte sans texte est « Sans titre »", () => {
    const nue: ElementEchange = { kind: "carte", canvas: "root", manifeste: { publie: ["x"] } };
    expect(sujetsDuProjet({ nue })[0].publie).toEqual(["Sans titre"]);
  });

  it("se dit en une ligne pour le choix d'un sujet", () => {
    const [local, brochage, clic] = sujetsDuProjet(elements);
    expect(libelleSujet(brochage)).toBe("table · publié par Brochage");
    expect(libelleSujet(clic)).toBe("publié par Copie");
    expect(libelleSujet(local)).toBe("publié par Brochage, Voisine");
    expect(libelleSujet({ ...local, publie: [] })).toBe("écouté par Autre, Voisine");
  });
});

describe("liensDe", () => {
  it("donne chaque sujet de la carte et les cartes au bout", () => {
    expect(liensDe(elements, "b")).toEqual([
      { sujet: "projet/brochage", type: "table", sens: "publie", cartes: ["Copie"] },
      // Un sujet sans « projet/ » reste dans son canevas : « Autre » est ailleurs.
      { sujet: "local", type: "", sens: "publie", cartes: ["Voisine"] },
    ]);
    expect(liensDe(elements, "a")).toEqual([
      { sujet: "projet/clic", type: "", sens: "publie", cartes: ["Autre"] },
      { sujet: "projet/brochage", type: "table", sens: "ecoute", cartes: ["Brochage"] },
    ]);
    // Un sujet dans les deux sens est partagé, une seule fois ; jamais avec elle-même.
    expect(liensDe(elements, "d")).toEqual([{ sujet: "local", type: "", sens: "partage", cartes: ["Brochage"] }]);
    for (const id of ["v", "w", "absente"]) expect(liensDe(elements, id)).toEqual([]);
  });

  it("une carte liée dans les deux sens n'est nommée qu'une fois, une carte sans titre aussi", () => {
    const e = {
      x: carte("X", "root", { publie: ["s"], ecoute: ["s"] }),
      y: carte("Y", "root", { publie: ["s"], ecoute: ["s"] }),
      z: carte("  ", "root", { ecoute: ["s"] }),
    };
    expect(liensDe(e, "x")).toEqual([{ sujet: "s", type: "", sens: "partage", cartes: ["Y", "Sans titre"] }]);
  });

  it("se dit en mots", () => {
    expect(dire({ sujet: "s", type: "table", sens: "publie", cartes: ["A", "B"] })).toBe("Envoie à A, B");
    expect(dire({ sujet: "s", type: "", sens: "ecoute", cartes: ["A"] })).toBe("Reçoit de A");
    expect(dire({ sujet: "s", type: "", sens: "partage", cartes: ["A"] })).toBe("Partage avec A");
    expect(dire({ sujet: "s", type: "", sens: "publie", cartes: [] })).toBe("Envoie, mais aucune carte n'écoute encore");
    expect(dire({ sujet: "s", type: "", sens: "ecoute", cartes: [] })).toBe("Attend : aucune carte ne publie encore");
    expect(dire({ sujet: "s", type: "", sens: "partage", cartes: [] })).toBe("Partagé, mais aucune autre carte ne s'en sert encore");
  });
});
