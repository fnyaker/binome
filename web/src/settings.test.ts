import { describe, expect, it } from "vitest";

import type { ConfigOption, DetectedAgent, ProjectAgent, Settings } from "./api";
import * as T from "./settings";

const settings = (): Settings => ({ theme: "system", agents: {}, defaultAgent: null, writeMode: "direct" });

const agent = (id: string, options: ConfigOption[] = []): DetectedAgent => ({
  id,
  name: id,
  vendor: "",
  path: `/bin/${id}`,
  version: null,
  acp: { program: id, args: [] },
  enabled: true,
  status: {
    state: "ready",
    handshake: {
      protocolVersion: 1,
      agentName: id,
      agentVersion: null,
      authMethods: [],
      capabilities: null,
      options,
    },
  },
});

describe("phrase de suppression", () => {
  it("reprend le premier mot du nom, comme le moteur", () => {
    expect(T.deletePhrase("Calcul quantique")).toBe("supprimer calcul");
    expect(T.deletePhrase("  Été 2026 !")).toBe("supprimer été");
    expect(T.deletePhrase("!!!")).toBe("supprimer projet");
  });

  it("ignore la casse et les espaces en trop", () => {
    expect(T.confirmsDelete("Calcul quantique", "  Supprimer   CALCUL ")).toBe(true);
    expect(T.confirmsDelete("Calcul quantique", "supprimer")).toBe(false);
    expect(T.confirmsDelete("Calcul quantique", "supprimer quantique")).toBe(false);
  });
});

describe("réglages des agents", () => {
  it("un agent sans préférence est actif", () => {
    expect(T.agentPrefs(settings(), "codex")).toEqual({ enabled: true, model: null, effort: null });
  });

  it("modifie les préférences d'un agent sans toucher l'original", () => {
    const s = settings();
    const next = T.withAgentPrefs(s, "codex", { enabled: false });
    expect(next.agents.codex).toEqual({ enabled: false, model: null, effort: null });
    expect(s.agents).toEqual({});
    const again = T.withAgentPrefs(next, "codex", { model: "gpt" });
    expect(again.agents.codex).toEqual({ enabled: false, model: "gpt", effort: null });
  });

  it("désactiver l'agent par défaut le retire du défaut", () => {
    const s = { ...settings(), defaultAgent: "codex" };
    expect(T.withAgentPrefs(s, "codex", { enabled: false }).defaultAgent).toBeNull();
    expect(T.withAgentPrefs(s, "opencode", { enabled: false }).defaultAgent).toBe("codex");
  });

  it("lit les options de modèle et d'effort d'un agent prêt", () => {
    const model = { id: "m", name: "Modèle", category: "model", currentValue: "a", values: [{ value: "a", name: "A" }] };
    const effort = { id: "e", name: "Effort", category: "thought_level", currentValue: "low", values: [] };
    const a = agent("opencode", [model, effort]);
    expect(T.optionOf(a, "model")).toBe(model);
    expect(T.optionOf(a, "thought_level")).toBe(effort);
    expect(T.optionOf(a, "mode")).toBeUndefined();
    expect(T.optionOf({ ...a, status: { state: "detected" } }, "model")).toBeUndefined();
  });
});

describe("agents d'un projet", () => {
  const list: ProjectAgent[] = [
    { id: "a", model: null, effort: null },
    { id: "b", model: "m", effort: null },
  ];

  it("ajoute un agent avec ses préférences, une seule fois", () => {
    const s = T.withAgentPrefs(settings(), "c", { model: "x", effort: "high" });
    const next = T.addProjectAgent(list, "c", s);
    expect(next.at(-1)).toEqual({ id: "c", model: "x", effort: "high" });
    expect(T.addProjectAgent(next, "c", s)).toBe(next);
    expect(list).toHaveLength(2);
  });

  it("retire, modifie et met un agent en premier (par défaut)", () => {
    expect(T.removeProjectAgent(list, "a").map((a) => a.id)).toEqual(["b"]);
    expect(T.updateProjectAgent(list, "a", { effort: "low" })[0]).toEqual({ id: "a", model: null, effort: "low" });
    expect(T.updateProjectAgent(list, "a", { effort: "low" })[1]).toBe(list[1]);
    expect(T.makeDefaultAgent(list, "b").map((a) => a.id)).toEqual(["b", "a"]);
    expect(T.makeDefaultAgent(list, "z")).toBe(list);
  });
});

describe("thème", () => {
  it("pose le thème sur la page, ou le retire pour suivre le système", () => {
    T.applyTheme("dark");
    expect(document.documentElement.dataset.theme).toBe("dark");
    T.applyTheme("system");
    expect(document.documentElement.dataset.theme).toBeUndefined();
  });
});

describe("libellés des choix", () => {
  it("affiche le nom d'un modèle ou d'un effort, sinon sa valeur", () => {
    const model = { id: "m", name: "Modèle", category: "model", currentValue: "a", values: [{ value: "a", name: "Modèle A" }] };
    const a = agent("x", [model]);
    expect(T.choiceName(a, "model", "a")).toBe("Modèle A");
    expect(T.choiceName(a, "model", "z")).toBe("z");
    expect(T.choiceName(undefined, "model", "a")).toBe("a");
    expect(T.choiceName(a, "model", null)).toBeNull();
  });
});
