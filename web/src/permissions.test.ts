import { describe, expect, it } from "vitest";

import type { Settings } from "./api";
import type { Permission } from "./chat";
import { etat, overridesOf } from "./heritage";
import { AIDE_COMMANDES, FAMILLES, basculerFamille, ditDemande, quoiAccord } from "./permissions";

describe("familles d'outils", () => {
  it("se retirent et se rendent, dans un ordre fixe", () => {
    expect(basculerFamille([], "git")).toEqual(["git"]);
    expect(basculerFamille(["git"], "canevas")).toEqual(["canevas", "git"]);
    expect(basculerFamille(["canevas", "git"], "git")).toEqual(["canevas"]);
    expect(FAMILLES).toHaveLength(7);
  });
});

it("l'aide des commandes dit ce qui n'est pas garanti", () => {
  expect(AIDE_COMMANDES).toContain("Binome ne voit que les commandes que le harness lui demande");
  expect(AIDE_COMMANDES).toContain("conteneur");
});

it("un accord retenu se nomme par ce qu'il permet", () => {
  expect(quoiAccord({ agentId: "a", kind: "permission", at: "" })).toBe("Autorisation du harness");
  expect(quoiAccord({ agentId: "a", kind: "network", domain: "exemple.fr", at: "" })).toBe("Réseau : exemple.fr");
});

it("l'avis du canevas nomme l'agent, la demande et combien suivent", () => {
  const p = (agentId: string, title: string) => ({ agentId, title }) as Permission;
  const agents = [{ id: "a1", name: "Assistant" }];
  const une = p("a1", "rm -r build");
  expect(ditDemande([une], agents)).toBe("Assistant attend ton accord : rm -r build");
  expect(ditDemande([une, p("a2", "x")], agents)).toBe("Assistant attend ton accord (et une autre demande) : rm -r build");
  expect(ditDemande([p("a2", "x"), une, une], agents)).toBe("Un agent attend ton accord (et 2 autres demandes) : x");
});

it("une liste remplacée par l'agent, même vide, ne reprend rien du projet", () => {
  const s = { toolsOff: ["git"], commandAsk: ["sudo"] } as unknown as Settings;
  expect(etat(s, {}, {}, "commandAsk")).toMatchObject({ valeur: ["sudo"], source: "application" });
  expect(etat(s, { commandAsk: ["rm"] }, { commandAsk: [] }, "commandAsk")).toMatchObject({ valeur: [], remplace: true });
  expect(overridesOf({ toolsOff: [], commandBlock: ["rm"], commandAsk: null })).toEqual({ toolsOff: [], commandBlock: ["rm"] });
});
