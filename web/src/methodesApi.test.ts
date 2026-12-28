import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type BrouillonMethode, brouillonNeuf } from "./methodes";
import { enregistrerMethode, methodesApi } from "./methodesApi";

const appels: { route: string; methode: string; corps: unknown }[] = [];
let reponses: Response[];
const rendre = (corps: unknown, status = 200) => reponses.push(new Response(typeof corps === "string" ? corps : JSON.stringify(corps), { status }));

beforeEach(() => {
  appels.length = 0;
  reponses = [];
  vi.stubGlobal("fetch", async (route: string, init: RequestInit) => {
    appels.push({ route, methode: init.method!, corps: init.body === undefined ? undefined : JSON.parse(init.body as string) });
    return reponses.shift() ?? new Response("{}");
  });
});
afterEach(() => vi.unstubAllGlobals());

const m = methodesApi("p 1");
const R = "/api/projects/p%201/methodes";
const saisie = { description: "d", mots: ["a"], outils: [], rigueur: "rappeler", texte: "t", empreinte: "e" } as const;

describe("les routes de docs/methodes.md § 7", () => {
  it.each<[string, () => Promise<unknown>, string, string, unknown]>([
    ["l'état", () => m.etat(), "GET", "", undefined],
    ["lire", () => m.lire("projet", "a b"), "GET", "/projet/a%20b", undefined],
    ["écrire", () => m.ecrire("commun", "a", { ...saisie, mots: ["a"], outils: [] }), "PUT", "/commun/a", saisie],
    ["retirer", () => m.retirer("projet", "a"), "DELETE", "/projet/a", undefined],
    ["couper", () => m.couper("livree", "a", true), "POST", "/livree/a/coupee", { coupee: true }],
    ["accepter", () => m.accepter("projet", "a", "e1"), "POST", "/projet/a/accepter", { empreinte: "e1" }],
    ["copier", () => m.copier("livree", "a", "commun"), "POST", "/livree/a/copier", { vers: "commun" }],
    ["lire un de ses fichiers", () => m.fichier("commun", "a", "scripts/é à.sh"), "GET", "/commun/a/fichier?chemin=scripts%2F%C3%A9+%C3%A0.sh", undefined],
    ["lire une version", () => m.version("projet", "a", "v/1"), "GET", "/projet/a/versions/v%2F1", undefined],
    ["remettre une version", () => m.remettre("projet", "a", "v1"), "POST", "/projet/a/versions/v1/remettre", {}],
  ])("%s", async (_, agir, methode, route, corps) => {
    await agir();
    expect(appels).toEqual([{ route: R + route, methode, corps }]);
  });

  it("rend les mots du moteur quand il refuse", async () => {
    rendre("Trop de méthodes : 200 au plus.", 400);
    await expect(m.etat()).rejects.toThrow("Trop de méthodes : 200 au plus.");
  });
});

describe("enregistrer", () => {
  const b = (plus: Partial<BrouillonMethode> = {}): BrouillonMethode => ({ ...brouillonNeuf(), nom: "a", description: "d", texte: "t", empreinte: "e1", ...plus });

  it("écrit là d'où elle vient, avec l'empreinte lue", async () => {
    rendre({ nom: "a", empreinte: "e2" });
    expect(await enregistrerMethode(m, b({ source: "commun" }))).toEqual({ methode: { nom: "a", empreinte: "e2" } });
    expect(appels).toEqual([{ route: `${R}/commun/a`, methode: "PUT", corps: { ...saisie, mots: [], empreinte: "e1" } }]);
  });

  it("une livrée se copie d'abord entière dans le projet", async () => {
    rendre({ empreinte: "copie" });
    rendre({ empreinte: "e2" });
    expect(await enregistrerMethode(m, b({ source: "livree" }))).toEqual({ methode: { empreinte: "e2" } });
    expect(appels.map((a) => [a.methode, a.route.slice(R.length)])).toEqual([["POST", "/livree/a/copier"], ["PUT", "/projet/a"]]);
    expect(appels[0].corps).toEqual({ vers: "projet" });
    expect((appels[1].corps as { empreinte: string }).empreinte).toBe("copie");
  });

  it("changée entre-temps : rend celle d'à présent, sans rien écrire", async () => {
    rendre("Elle a changé.", 409);
    rendre({ empreinte: "autre" });
    expect(await enregistrerMethode(m, b())).toEqual({ conflit: { empreinte: "autre" } });
    expect(appels.map((a) => [a.methode, a.route.slice(R.length)])).toEqual([["PUT", "/projet/a"], ["GET", "/projet/a"]]);
  });

  it("une livrée copiée par un autre pendant ce temps : celle du projet", async () => {
    rendre("Le nom est pris.", 409);
    rendre({ empreinte: "autre" });
    expect(await enregistrerMethode(m, b({ source: "livree" }))).toEqual({ conflit: { empreinte: "autre" } });
    expect(appels[1].route).toBe(`${R}/projet/a`);
  });

  it("retirée entre-temps : il n'y en a plus", async () => {
    rendre("Elle a changé.", 409);
    rendre("Introuvable.", 404);
    expect(await enregistrerMethode(m, b())).toEqual({ conflit: null });
  });

  it("toute autre erreur se dit telle quelle", async () => {
    rendre("Nom invalide.", 400);
    await expect(enregistrerMethode(m, b())).rejects.toThrow("Nom invalide.");
    expect(appels).toHaveLength(1);
    rendre("Elle a changé.", 409);
    rendre("Disque plein.", 500);
    await expect(enregistrerMethode(m, b())).rejects.toThrow("Disque plein.");
  });
});
