import { readFileSync } from "node:fs";

import { expect, it } from "vitest";

import * as api from "./api";
import { garderJeton, sessionToken } from "./jeton";

// Les constantes de module lisent `tr` à leur chargement : un module chargé avant
// que la langue soit choisie resterait en français.
it("avant la langue, la page ne charge que son jeton et la langue, qui ne chargent rien", () => {
  const charges = (fichier: string) =>
    [...readFileSync(new URL(fichier, import.meta.url), "utf8").matchAll(/^(?:import|export)\s(?!type\b)[^;]*?["'](\.[^"']+)["'];/gm)].map((m) => m[1]);
  expect(charges("./entree.ts")).toEqual(["./jeton", "./langues/langue"]);
  expect(charges("./jeton.ts")).toEqual([]);
  expect(charges("./langues/langue.ts")).toEqual([]);
});

it("le reste de la page prend le jeton au même endroit", () => {
  expect(api.sessionToken).toBe(sessionToken);
  expect(api.garderJeton).toBe(garderJeton);
});
