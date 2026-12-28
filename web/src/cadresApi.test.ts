import { afterEach, expect, it, vi } from "vitest";

import { ranger } from "./cadresApi";

afterEach(() => vi.unstubAllGlobals());

it("demande au moteur de ranger, et rend de quoi l'annuler", async () => {
  sessionStorage.setItem("binome.token", "jeton");
  const rendu = { elements: ["a"], avant: [], apres: [] };
  const fetch = vi.fn(async (_url: string, _init: RequestInit) => new Response(JSON.stringify(rendu)));
  vi.stubGlobal("fetch", fetch);
  await expect(ranger("p 1", { cadre: "c" })).resolves.toEqual(rendu);
  expect(fetch.mock.calls[0]).toEqual([
    "/api/projects/p%201/ranger",
    { method: "POST", headers: { "content-type": "application/json", "x-binome-token": "jeton", "x-binome-acteur": expect.any(String) }, body: '{"cadre":"c"}' },
  ]);
});

it("dit pourquoi il ne range pas", async () => {
  vi.stubGlobal("fetch", async () => new Response("Projet archivé.", { status: 403 }));
  await expect(ranger("p", { canevas: "root" })).rejects.toThrow(/^Projet archivé\.$/);
  vi.stubGlobal("fetch", async () => new Response("", { status: 502 }));
  await expect(ranger("p", { elements: [] })).rejects.toThrow(/^Erreur 502$/);
});
