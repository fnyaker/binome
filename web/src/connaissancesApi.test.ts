import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { connaissancesApi } from "./connaissancesApi";

const appels: { route: string; methode: string; corps: unknown }[] = [];
let reponse: () => Response;

beforeEach(() => {
  appels.length = 0;
  reponse = () => new Response("[]");
  vi.stubGlobal("fetch", async (route: string, init: RequestInit) => {
    appels.push({ route, methode: init.method!, corps: init.body === undefined ? undefined : JSON.parse(init.body as string) });
    return reponse();
  });
});
afterEach(() => vi.unstubAllGlobals());

const c = connaissancesApi("p 1");
const R = "/api/projects/p%201/connaissances";

describe("les routes de docs/connaissances.md § 7", () => {
  it.each<[string, () => Promise<unknown>, string, string, unknown]>([
    ["chercher", () => c.chercher("banc & d'essai", []), "GET", "/chercher?q=banc+%26+d%27essai&limite=30", undefined],
    ["chercher dans des types", () => c.chercher("a", ["carte", "message"]), "GET", "/chercher?q=a&types=carte%2Cmessage&limite=30", undefined],
    ["l'état", () => c.etat(), "GET", "/etat", undefined],
    ["refaire", () => c.refaire(), "POST", "/refaire", {}],
    ["les questions", () => c.questions(), "GET", "/questions", undefined],
  ])("%s", async (_, agir, methode, route, corps) => {
    await agir();
    expect(appels).toEqual([{ route: R + route, methode, corps }]);
  });

  it("rend les mots du moteur quand il refuse", async () => {
    reponse = () => new Response("L'index est abîmé.", { status: 500 });
    await expect(c.etat()).rejects.toThrow("L'index est abîmé.");
  });
});
