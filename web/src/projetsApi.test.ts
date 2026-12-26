import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { projetsApi } from "./projetsApi";

let appels: { route: string; init: RequestInit }[];
let reponse: () => Response;

beforeEach(() => {
  appels = [];
  reponse = () => new Response('{"ok":1}');
  sessionStorage.setItem("binome.token", "jeton");
  vi.stubGlobal("fetch", async (route: string, init: RequestInit) => {
    appels.push({ route, init });
    return reponse();
  });
});
afterEach(() => vi.unstubAllGlobals());

describe("les routes des modèles de projet (docs/modeles-de-projet.md § 6)", () => {
  it.each<[string, () => Promise<unknown>, string, unknown]>([
    ["les modèles", () => projetsApi.lister(), "GET /api/modeles-de-projet", undefined],
    ["l'aperçu", () => projetsApi.apercu("hw", ["a/b"]), "POST /api/modeles-de-projet/apercu", { modele: "hw", options: ["a/b"] }],
    ["effacer", () => projetsApi.effacer("a b"), "DELETE /api/modeles-de-projet/a%20b", undefined],
    ["créer", () => projetsApi.creer("P", "hw", []), "POST /api/projects", { name: "P", modele: "hw", options: [] }],
    ["ce qu'a reçu un projet", () => projetsApi.recu("p 1"), "GET /api/projects/p%201/modele-de-projet", undefined],
    ["ajouter", () => projetsApi.ajouter("p", "hw", ["a"], true), "POST /api/projects/p/options", { modele: "hw", options: ["a"], encore: true }],
    [
      "garder",
      () => projetsApi.garder("p", { nom: "N", description: "D", etat: false }),
      "POST /api/projects/p/modele-de-projet",
      { nom: "N", description: "D", etat: false },
    ],
  ])("%s", async (_, appeler, route, corps) => {
    expect(await appeler()).toEqual({ ok: 1 });
    expect(appels).toHaveLength(1);
    const { init } = appels[0];
    expect(`${init.method} ${appels[0].route}`).toBe(route);
    expect(init.body === undefined ? undefined : JSON.parse(init.body as string)).toEqual(corps);
    expect(init.headers).toEqual({ "content-type": "application/json", "x-binome-token": "jeton", "x-binome-acteur": expect.any(String) });
  });

  it("une réponse vide n'est pas une erreur", async () => {
    reponse = () => new Response(null, { status: 204 });
    expect(await projetsApi.effacer("m")).toBeUndefined();
  });

  it("un refus porte la phrase du moteur, ou son numéro", async () => {
    reponse = () => new Response("Ce modèle est livré avec Binome.", { status: 403 });
    await expect(projetsApi.effacer("m")).rejects.toThrow(/^Ce modèle est livré avec Binome\.$/);
    reponse = () => new Response("", { status: 500 });
    await expect(projetsApi.lister()).rejects.toThrow("Erreur 500");
  });

  it("un moteur injoignable se dit", async () => {
    vi.stubGlobal("fetch", () => Promise.reject(new TypeError("Failed to fetch")));
    await expect(projetsApi.lister()).rejects.toThrow("Binome ne répond pas. Réessaie dans un instant.");
  });
});
