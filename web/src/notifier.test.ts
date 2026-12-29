import { describe, expect, it } from "vitest";

import * as N from "./notifier";
import type { ObservationJSON } from "./schema";

const agents = [
  { id: "a1", name: "Assistant" },
  { id: "a2", name: "Critique" },
  { id: "a3", name: "Rédacteur" },
];

const obs = (patch: Partial<ObservationJSON> = {}): ObservationJSON => ({
  agent: "a1",
  agentName: "Assistant",
  action: "notifier",
  ...patch,
});

describe("bouton « Notifier l'agent »", () => {
  it("propose l'agent par défaut, les autres, puis tous", () => {
    expect(N.optionsNotifier(agents)).toEqual([
      { valeur: "", libelle: "Assistant (par défaut)" },
      { valeur: "a2", libelle: "Critique" },
      { valeur: "a3", libelle: "Rédacteur" },
      { valeur: "tous", libelle: "@tous" },
    ]);
    expect(N.optionsNotifier([])).toEqual([]);
    expect(N.optionsNotifier([agents[0]])).toEqual([{ valeur: "", libelle: "Assistant (par défaut)" }]);
  });

  it("compte ce qui attend la cible choisie", () => {
    const counts = { a1: 2, a2: 5 };
    expect(N.enAttente(counts, "", agents)).toBe(2);
    expect(N.enAttente(counts, "a2", agents)).toBe(5);
    expect(N.enAttente(counts, "a3", agents)).toBe(0);
    // Tous : l'agent le plus en retard.
    expect(N.enAttente(counts, "tous", agents)).toBe(5);
    expect(N.enAttente({}, "tous", agents)).toBe(0);
    expect(N.enAttente(counts, "", [])).toBe(0);
    // Sans agent, aucune clé n'est lue, même une clé « undefined ».
    expect(N.enAttente({ undefined: 4 }, "", [])).toBe(0);
    expect(N.enAttente({}, "", agents)).toBe(0);
  });

  it("dit au moteur à qui envoyer", () => {
    expect(N.messageNotifier("")).toEqual({ type: "notify" });
    expect(N.messageNotifier("a2")).toEqual({ type: "notify", agentId: "a2" });
    expect(N.messageNotifier("tous")).toEqual({ type: "notify", all: true });
  });

  it("garde la cible si elle existe encore, sinon l'agent par défaut", () => {
    expect(N.cibleValide("a2", agents)).toBe("a2");
    expect(N.cibleValide("tous", agents)).toBe("tous");
    expect(N.cibleValide("", agents)).toBe("");
    expect(N.cibleValide("parti", agents)).toBe("");
    // L'agent par défaut n'a pas d'option à lui : c'est la valeur vide.
    expect(N.cibleValide("a1", agents)).toBe("");
  });

  it("annonce le nombre de changements en attente", () => {
    expect(N.libelleNotifier(0)).toBe("Notifier l'agent : aucun changement en attente");
    expect(N.libelleNotifier(1)).toBe("Notifier l'agent : 1 changement en attente");
    expect(N.libelleNotifier(4)).toBe("Notifier l'agent : 4 changements en attente");
  });
});

describe("observations", () => {
  const all = {
    o1: obs({ element: "n1" }),
    o2: obs({ element: "n2", agent: "a2", agentName: "Critique" }),
    o3: obs({ canvas: "root", action: "fil", base: "Relecteur" }),
    o4: obs({ element: "n1", agent: "a9", agentName: "Ancien" }),
  };

  it("trouve celles d'un élément ou d'un canevas", () => {
    expect(N.observationsDe(all, { element: "n1" }).map(([id]) => id)).toEqual(["o1", "o4"]);
    expect(N.observationsDe(all, { canvas: "root" }).map(([id]) => id)).toEqual(["o3"]);
    expect(N.observationsDe(all, { element: "n3" })).toEqual([]);
    expect(N.observationsDe(undefined, { element: "n1" })).toEqual([]);
    // Une observation de canevas ne marque pas ses éléments, et inversement.
    expect(N.observationsDe(all, { canvas: "n1" })).toEqual([]);
    expect(N.observationsDe(all, {})).toEqual([]);
  });

  it("nomme l'agent qui observe, et dit s'il ouvrira un fil", () => {
    expect(N.libelleObservation(all.o1, agents)).toBe("observé par Assistant");
    expect(N.libelleObservation(all.o3, agents)).toBe("observé par Assistant (dans un nouveau fil)");
    // Rangée avant les fils, elle garde son ancien nom.
    expect(N.libelleObservation(obs({ action: "sous_agent" }), agents)).toBe("observé par Assistant (dans un nouveau fil)");
    // Hors du fil principal, l'id est suivi de celui du fil.
    expect(N.libelleObservation(obs({ agent: "a2@f1", agentName: "Ancien" }), agents)).toBe("observé par Critique");
    // Un agent renommé : son nom actuel ; un agent parti : le nom gardé.
    expect(N.libelleObservation(all.o1, [{ id: "a1", name: "Aide" }])).toBe("observé par Aide");
    expect(N.libelleObservation(all.o4, agents)).toBe("observé par Ancien");
    expect(N.libelleObservation(obs({ agentName: "" , agent: "a9" }), agents)).toBe("observé par a9");
  });
});
