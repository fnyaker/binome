import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { MODELES_CHANGES, imageApi, modelesImage } from "./imageApi";

const appels: { route: string; methode: string; corps: unknown; entetes: Record<string, string>; signal?: AbortSignal | null }[] = [];
let reponse: { statut: number; corps: string; entetes?: Record<string, string> };

beforeEach(() => {
  appels.length = 0;
  reponse = { statut: 200, corps: "" };
  sessionStorage.setItem("binome.token", "jeton");
  localStorage.setItem("binome.name", "Ada");
  vi.stubGlobal("fetch", async (route: string, init: RequestInit) => {
    const corps = typeof init.body === "string" ? JSON.parse(init.body) : init.body;
    appels.push({ route, methode: init.method!, corps, entetes: init.headers as Record<string, string>, signal: init.signal });
    return new Response(reponse.statut === 204 ? null : reponse.corps, { status: reponse.statut, headers: reponse.entetes });
  });
});
afterEach(() => vi.unstubAllGlobals());

const p = imageApi("p 1");
const R = "/api/projects/p%201/images";
const pile = [{ op: "tourner", degres: 90 }] as const;

describe("les routes d'un projet (docs/images.md § 5)", () => {
  it("un aperçu rend l'image et sa vraie taille", async () => {
    reponse = { statut: 200, corps: "png", entetes: { "x-image-largeur": "4000", "x-image-hauteur": "3000" } };
    const a = await p.apercu("a.png", [...pile], 800);
    expect(await a.image.text()).toBe("png");
    expect(a.taille).toEqual({ w: 4000, h: 3000 });
    expect(appels).toMatchObject([{ route: `${R}/apercu`, methode: "POST", corps: { chemin: "a.png", operations: pile, cote: 800 } }]);
    expect(appels[0].entetes["x-binome-token"]).toBe("jeton");
  });

  it("sans sa taille, l'image montre la sienne", async () => {
    expect((await p.apercu("a.png", [], 800)).taille).toBeNull();
    reponse.entetes = { "x-image-largeur": "4000" };
    expect((await p.apercu("a.png", [], 800)).taille).toBeNull();
    reponse.entetes = { "x-image-hauteur": "4000" };
    expect((await p.apercu("a.png", [], 800)).taille).toBeNull();
  });

  it("un refus garde son texte", async () => {
    reponse = { statut: 400, corps: "Cette image est trop grande." };
    await expect(p.apercu("a.png", [], 800)).rejects.toThrow("Cette image est trop grande.");
    reponse = { statut: 409, corps: "" };
    await expect(p.enregistrer({ chemin: "a.png", operations: [], vers: "a.png", base: "e" })).rejects.toThrow("Erreur 409");
  });

  it("s'enregistre au nom de l'humain", async () => {
    reponse.corps = '{"chemin":"a-2.png","empreinte":"e","largeur":1,"hauteur":2}';
    expect(await p.enregistrer({ chemin: "a.png", operations: [...pile], vers: "" })).toEqual({ chemin: "a-2.png", empreinte: "e", largeur: 1, hauteur: 2 });
    expect(appels).toMatchObject([{ route: `${R}/enregistrer`, methode: "POST", corps: { chemin: "a.png", operations: pile, vers: "", nom: "Ada" } }]);
  });

  it("lance, liste et arrête des travaux", async () => {
    reponse.corps = '{"id":"t"}';
    expect(await p.creer({ modele: "m", description: "un chat", format: "carre", transparent: true, carte: "c" })).toEqual({ id: "t" });
    await p.modifier({ modele: "m", chemin: "a.png", description: "plus gai", zone: [0, 0, 1, 1], carte: "c" });
    await p.script({ chemin: "a.png", langage: "sh", script: "x", carte: "c" });
    reponse.corps = '{"travaux":[{"id":"t"}]}';
    expect(await p.travaux()).toEqual([{ id: "t" }]);
    reponse = { statut: 204, corps: "" };
    await p.arreter("t/1");
    expect(appels.map((a) => [a.methode, a.route, a.corps])).toEqual([
      ["POST", `${R}/creer`, { modele: "m", description: "un chat", format: "carre", transparent: true, carte: "c" }],
      ["POST", `${R}/modifier`, { modele: "m", chemin: "a.png", description: "plus gai", zone: [0, 0, 1, 1], carte: "c" }],
      ["POST", `${R}/script`, { chemin: "a.png", langage: "sh", script: "x", carte: "c" }],
      ["GET", `${R}/travaux`, undefined],
      ["DELETE", `${R}/travaux/t%2F1`, undefined],
    ]);
  });
});

describe("les modèles, pour toute l'application", () => {
  const m = { id: "a b", nom: "OpenAI", sorte: "openai", adresse: "https://a/v1", modele: "" } as const;

  it("se listent", async () => {
    reponse.corps = '{"modeles":[{"id":"a"}]}';
    expect(await modelesImage.liste()).toEqual([{ id: "a" }]);
    expect(appels).toMatchObject([{ route: "/api/images/modeles", methode: "GET" }]);
    expect(appels[0].entetes["x-binome-token"]).toBe("jeton");
  });

  it("une clé se garde et se retire", async () => {
    reponse = { statut: 204, corps: "" };
    await modelesImage.garderCle("a b", "sk");
    await modelesImage.retirerCle("a b");
    expect(appels.map((a) => [a.methode, a.route, a.corps])).toEqual([
      ["PUT", "/api/images/modeles/a%20b/cle", { valeur: "sk" }],
      ["DELETE", "/api/images/modeles/a%20b/cle", undefined],
    ]);
  });

  it("s'essaient, avec la clé saisie ou celle gardée, et s'arrêtent", async () => {
    reponse.corps = '{"modeles":["x","y"]}';
    const c = new AbortController();
    expect(await modelesImage.essayer(m, "sk", c.signal)).toEqual(["x", "y"]);
    await modelesImage.essayer(m, "");
    expect(appels.map((a) => [a.methode, a.route, a.corps])).toEqual([
      ["POST", "/api/images/essai", { modele: m, cle: "sk" }],
      ["POST", "/api/images/essai", { modele: m }],
    ]);
    expect(appels[0].signal).toBe(c.signal);
    reponse = { statut: 400, corps: "Le serveur ne répond pas." };
    await expect(modelesImage.essayer(m, "")).rejects.toThrow("Le serveur ne répond pas.");
  });

  it("annoncent leur changement par un événement nommé", () => expect(MODELES_CHANGES).toBe("binome:modeles-image"));
});
