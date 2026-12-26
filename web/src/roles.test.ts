import { describe, expect, it } from "vitest";

import type { Role } from "./api";
import { ajouterRole, changerRole, donnerRole, erreurNomRole, roleDe } from "./roles";

const r = (id: string, name: string, plus: Partial<Role> = {}): Role => ({ id, name, prompt: "", ...plus });
const roles = [r("a", "Architecte"), r("b", "Relecteur", { readOnly: true })];

describe("rôles", () => {
  it("en ajoute un, avec un nom libre", () => {
    const un = ajouterRole(roles, "c");
    expect(un.slice(0, 2)).toEqual(roles);
    expect(un[2]).toEqual(r("c", "Nouveau rôle"));
    expect(ajouterRole([...un, r("x", " nouveau RÔLE 2 ")], "d").at(-1)!.name).toBe("Nouveau rôle 3");
    expect(ajouterRole([])[0].id).toMatch(/^[0-9a-f-]{36}$/);
  });

  it("change le bon", () => {
    expect(changerRole(roles, "b", { name: "Z" })).toEqual([roles[0], r("b", "Z", { readOnly: true })]);
    expect(roleDe(roles, "b")).toBe(roles[1]);
    expect(roleDe(roles, null)).toBeUndefined();
  });

  it("refuse un nom vide ou déjà pris, sauf le sien", () => {
    expect(erreurNomRole(roles, "a", "  ")).toBe("un rôle doit avoir un nom");
    expect(erreurNomRole(roles, "a", " relecteur ")).toBe("un rôle s'appelle déjà « relecteur »");
    expect(erreurNomRole(roles, "b", "relecteur")).toBeNull();
  });

  it("donne le modèle conseillé avec le rôle, et ne touche à rien sans", () => {
    expect(donnerRole(undefined)).toEqual({ role: null });
    expect(donnerRole(roles[0])).toEqual({ role: "a" });
    expect(donnerRole(r("a", "A", { advised: { harness: "codex" } }))).toEqual({ role: "a", harness: "codex", model: null, effort: null });
    expect(donnerRole(r("a", "A", { advised: { harness: "codex", model: "m", effort: "high" } }))).toMatchObject({ model: "m", effort: "high" });
  });
});

it("deux noms ne diffèrent pas par la casse seule, mais par leurs lettres oui", () => {
  const roles = [{ id: "a", name: "Straße", prompt: "" }];
  expect(erreurNomRole(roles, "b", "STRAßE")).not.toBeNull();
  expect(erreurNomRole(roles, "b", "Strasse")).toBeNull();
});
