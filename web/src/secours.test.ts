import { describe, expect, it } from "vitest";

import type { ProjectAgent, Secours } from "./api";
import { MAX_SECOURS, ajouter, changerHarness, deplacer, enPlace, proposer, retirer } from "./secours";

const s = (harness: string, model: string | null = null): Secours => ({ harness, model, effort: null });
const liste = [s("claude", "a"), s("codex", "b"), s("opencode")];

describe("modèles de secours", () => {
  it("change l'ordre, sans sortir de la liste", () => {
    expect(deplacer(liste, 1, -1)).toEqual([liste[1], liste[0], liste[2]]);
    expect(deplacer(liste, 1, 1)).toEqual([liste[0], liste[2], liste[1]]);
    expect(deplacer(liste, 0, -1)).toEqual(liste);
    expect(deplacer(liste, 2, 1)).toEqual(liste);
  });

  it("retire et remplace à sa place", () => {
    expect(retirer(liste, 1)).toEqual([liste[0], liste[2]]);
    expect(enPlace(liste, 1, { model: "z" })).toEqual([liste[0], s("codex", "z"), liste[2]]);
  });

  it("oublie le modèle et l'effort d'un autre harness", () => {
    expect(changerHarness([{ harness: "claude", model: "a", effort: "high" }], 0, "codex")).toEqual([s("codex")]);
    expect(liste[0].model).toBe("a");
  });

  it("propose un harness pas encore dans la liste, sinon un modèle qui n'y est pas", () => {
    const harness = [
      { id: "claude", modeles: ["a", "c"] },
      { id: "codex", modeles: [] },
    ];
    expect(proposer([], harness)).toEqual(s("claude"));
    expect(proposer([s("claude")], harness)).toEqual(s("codex"));
    expect(proposer([s("claude"), s("codex")], harness)).toEqual(s("claude", "a"));
    expect(proposer([s("claude"), s("codex"), s("claude", "a")], harness)).toEqual(s("claude", "c"));
    // Un autre effort compte comme un autre choix : le modèle nu reste libre.
    expect(proposer([{ harness: "claude", model: null, effort: "high" }], [harness[0]])).toEqual(s("claude"));
    expect(proposer([s("claude"), s("codex"), s("claude", "a"), s("claude", "c")], harness)).toBeNull();
    expect(proposer([], [])).toBeNull();
  });

  it("s'arrête au plus grand nombre", () => {
    const pleine = Array.from({ length: MAX_SECOURS }, (_, i) => s("claude", `m${i}`));
    expect(proposer(pleine, [{ id: "codex", modeles: [] }])).toBeNull();
    expect(proposer(pleine.slice(1), [{ id: "codex", modeles: [] }])).toEqual(s("codex"));
    expect(ajouter(liste, s("x"))).toEqual([...liste, s("x")]);
  });
});

// Le type d'un agent accepte la liste, comme le moteur l'envoie.
const _: ProjectAgent = { id: "a", name: "A", harness: "claude", model: null, effort: null, modelFallback: liste };
void _;
