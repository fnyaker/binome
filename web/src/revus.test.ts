import { createEffect, createRoot } from "solid-js";
import { beforeEach, expect, it, vi } from "vitest";

import { creerRevus, revusDe } from "./revus";

beforeEach(() => localStorage.clear());

it("retient ce que l'humain a décidé d'un bloc, d'une fois à l'autre", () => {
  const r = creerRevus("p");
  expect(r.lire("a")).toBeUndefined();
  r.noter("a", "garde");
  r.noter("b", "rejete");
  expect([r.lire("a"), r.lire("b")]).toEqual(["garde", "rejete"]);
  expect(creerRevus("p").lire("b")).toBe("rejete");
  expect(creerRevus("q").lire("b")).toBeUndefined();
  r.noter("a", null);
  expect(creerRevus("p").lire("a")).toBeUndefined();
});

it("dit ce qui change à qui le regarde", () => {
  const r = creerRevus("p");
  const vus: unknown[] = [];
  createRoot(() => createEffect(() => vus.push(r.lire("a"))));
  r.noter("a", "garde");
  expect(vus).toEqual([undefined, "garde"]);
});

it("oublie les plus anciens au-delà de mille", () => {
  const r = creerRevus("p");
  for (let i = 0; i <= 1000; i++) r.noter(`b${i}`, "garde");
  expect([r.lire("b0"), r.lire("b1"), r.lire("b1000")]).toEqual([undefined, "garde", "garde"]);
  // Redécider le rend récent.
  r.noter("b1", "rejete");
  r.noter("neuf", "garde");
  expect([r.lire("b1"), r.lire("b2")]).toEqual(["rejete", undefined]);
});

it("un stockage illisible ou plein ne gêne pas", () => {
  localStorage.setItem("binome.revus.p", "{");
  const r = creerRevus("p");
  vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
    throw new Error("plein");
  });
  r.noter("a", "garde");
  expect(r.lire("a")).toBe("garde");
  vi.restoreAllMocks();
  localStorage.setItem("binome.revus.p", '{"a":1}');
  expect(creerRevus("p").lire("a")).toBeUndefined();
});

it("les cartes d'un projet partagent leurs décisions", () => {
  expect(revusDe("x")).toBe(revusDe("x"));
  expect(revusDe("x")).not.toBe(revusDe("y"));
});
