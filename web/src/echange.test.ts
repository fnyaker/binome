import { afterEach, describe, expect, test, vi } from "vitest";

import { direBilan, direDeja, direTaille, echangeApi, libelleGenre, lireFichier, nomFichier, type Importe } from "./echange";

const importe = (plus: Partial<Importe> = {}): Importe => ({
  projet: { id: "p", name: "Reçu" } as Importe["projet"],
  elements: 0,
  cartes: 0,
  reseau: 0,
  documents: 0,
  flux: 0,
  messages: 0,
  fichiers: 0,
  attention: [],
  ecarts: [],
  plugins: [],
  ...plus,
});

const reponse = (corps: BodyInit | null, status = 200, headers: Record<string, string> = {}) => new Response(corps, { status, headers });

afterEach(() => vi.unstubAllGlobals());

describe("les phrases", () => {
  test("le bilan compte ce qui est arrivé, au singulier comme au pluriel", () => {
    expect(direBilan(importe())).toBe("Le projet est vide.");
    expect(direBilan(importe({ elements: 1 }))).toBe("Arrivés : 1 élément.");
    expect(direBilan(importe({ elements: 3, documents: 1, flux: 2, messages: 1, fichiers: 12 }))).toBe(
      "Arrivés : 3 éléments, 1 document, 2 flux, 1 message, 12 fichiers.",
    );
  });

  test("ce qui est déjà ici, et le genre", () => {
    expect(direDeja("identique")).toBe("Déjà ici");
    expect(direDeja("nom")).toBe("Ce nom est pris : il en recevra un autre");
    expect(direDeja(undefined)).toBe("");
    expect(["carte", "canevas", "flux", "role"].map((g) => libelleGenre(g as "carte"))).toEqual(["Carte", "Canevas", "Flux", "Rôle"]);
  });

  test("une taille se lit", () => {
    expect(direTaille(900)).toBe("1 Ko");
    expect(direTaille(1024 * 1024 - 1)).toBe("1024 Ko");
    expect(direTaille(1024 * 1024)).toBe("1 Mo");
    expect(direTaille(1.55 * 1024 * 1024)).toBe("1,6 Mo");
  });

  test("le nom d'un fichier partagé", () => {
    expect(nomFichier("Météo / Lyon : 3 ")).toBe("Météo Lyon 3.binome.json");
    expect(nomFichier("///")).toBe("partage.binome.json");
  });
});

test("un fichier partagé est du JSON, pas trop gros", async () => {
  expect(await lireFichier(new File(['{"binome":"partage"}'], "a.json"))).toEqual({ binome: "partage" });
  await expect(lireFichier(new File(["PK"], "a.zip"))).rejects.toThrow("n'a pas été partagé par Binome");
  const gros = { size: 32 * 1024 * 1024 + 1, text: () => Promise.resolve("{}") } as File;
  await expect(lireFichier(gros)).rejects.toThrow("trop gros");
  await expect(lireFichier({ ...gros, size: 32 * 1024 * 1024 } as File)).resolves.toEqual({});
});

describe("les appels", () => {
  test("exporter rend le fichier, son nom et ce qui n'y est pas", async () => {
    const f = vi.fn(async () =>
      reponse("zip", 200, {
        "content-disposition": "attachment; filename=\"M_t_o.binome\"; filename*=UTF-8''M%C3%A9t%C3%A9o.binome",
        "x-binome-ecarts": encodeURIComponent('[".env : secret"]'),
      }),
    );
    vi.stubGlobal("fetch", f);
    const r = await echangeApi.exporter("p 1", { fichiers: true, conversation: false });
    expect(f).toHaveBeenCalledWith("/api/projects/p%201/export?fichiers=true&conversation=false", expect.anything());
    expect([r.nom, r.ecarts, await r.contenu.text()]).toEqual(["Météo.binome", [".env : secret"], "zip"]);
  });

  test("les plugins choisis partent avec l'export, même aucun", async () => {
    const f = vi.fn(async (_url: string) => reponse("zip"));
    vi.stubGlobal("fetch", f);
    await echangeApi.exporter("p", { fichiers: true, conversation: true, plugins: ["meteo", "a.b"] });
    await echangeApi.exporter("p", { fichiers: true, conversation: true, plugins: [] });
    expect(f.mock.calls.map((c) => c[0].split("conversation=true")[1])).toEqual(["&plugins=meteo,a.b", "&plugins="]);
  });

  test("sans en-têtes, un nom et une liste vides de surprise", async () => {
    vi.stubGlobal("fetch", async () => reponse("zip"));
    const r = await echangeApi.exporter("p", { fichiers: false, conversation: true });
    expect([r.nom, r.ecarts]).toEqual(["projet.binome", []]);
  });

  test("importer envoie le fichier tel quel", async () => {
    const f = vi.fn(async (_url: string, _init: RequestInit) => reponse(JSON.stringify(importe())));
    vi.stubGlobal("fetch", f);
    const fichier = new File(["zip"], "a.binome");
    expect((await echangeApi.importer(fichier)).projet.name).toBe("Reçu");
    expect(f.mock.calls[0][0]).toBe("/api/importer");
    expect(f.mock.calls[0][1]).toMatchObject({ method: "POST", body: fichier });
  });

  test("partager et ouvrir", async () => {
    const f = vi.fn(async (_url: string, _init: RequestInit) => reponse("{}"));
    vi.stubGlobal("fetch", f);
    await echangeApi.partager({ projet: "p", cartes: ["c"] });
    await echangeApi.ouvrir({ projet: "p", niveau: "commun", fichier: {}, garder: ["role:r"] });
    expect(f.mock.calls.map((c) => [c[0], JSON.parse(c[1].body as string)])).toEqual([
      ["/api/partage", { projet: "p", cartes: ["c"] }],
      ["/api/partage/importer", { projet: "p", niveau: "commun", fichier: {}, garder: ["role:r"] }],
    ]);
  });

  test("un refus porte la phrase du moteur", async () => {
    vi.stubGlobal("fetch", async () => reponse("Ce fichier est abîmé.", 400));
    await expect(echangeApi.importer(new File([], "a"))).rejects.toThrow("Ce fichier est abîmé.");
    vi.stubGlobal("fetch", async () => reponse("", 500));
    await expect(echangeApi.partager({})).rejects.toThrow("Erreur 500");
    vi.stubGlobal("fetch", async () => Promise.reject(new TypeError("x")));
    await expect(echangeApi.partager({})).rejects.toThrow("Binome ne répond pas");
  });
});
