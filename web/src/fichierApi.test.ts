import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { fichierApi } from "./fichierApi";

const appels: { route: string; methode: string; corps: unknown; entetes: Record<string, string> }[] = [];
let reponse: { statut: number; corps: string } = { statut: 200, corps: "" };

beforeEach(() => {
  appels.length = 0;
  reponse = { statut: 200, corps: "" };
  sessionStorage.setItem("binome.token", "jeton");
  localStorage.setItem("binome.name", "Ada");
  vi.stubGlobal("fetch", async (route: string, init: RequestInit) => {
    appels.push({ route, methode: init.method!, corps: init.body, entetes: init.headers as Record<string, string> });
    return new Response(reponse.corps, { status: reponse.statut });
  });
});
afterEach(() => vi.unstubAllGlobals());

const f = fichierApi("p 1");
const R = "/api/projects/p%201/code";
const v = { version: 7, cote: "avant" } as const;

describe("les routes de la carte Fichier (docs/fichier.md § 6)", () => {
  it.each<[string, () => Promise<unknown>, string]>([
    ["ce qu'est un fichier", () => f.infos("a b.pdf"), "/infos?chemin=a+b.pdf"],
    ["ce qu'il était", () => f.infos("a.pdf", v), "/infos?chemin=a.pdf&version=7&cote=avant"],
    ["sa page", () => f.pageHtml("a.html", null), "/page-html?chemin=a.html"],
    ["une feuille", () => f.classeur("a.xlsx", "Été", v), "/classeur?chemin=a.xlsx&feuille=%C3%89t%C3%A9&version=7&cote=avant"],
    ["la première feuille", () => f.classeur("a.xlsx", null, null), "/classeur?chemin=a.xlsx"],
    ["où en est un document", () => f.document("a.docx", v), "/document?chemin=a.docx&version=7&cote=avant"],
    ["les récents", () => f.recents(), "/recents"],
  ])("%s", async (_, appeler, route) => {
    reponse.corps = '{"ok":1}';
    expect(await appeler()).toEqual({ ok: 1 });
    expect(appels).toMatchObject([{ route: R + route, methode: "GET" }]);
    expect(appels[0].entetes["x-binome-token"]).toBe("jeton");
  });

  it("les octets se lisent entiers", async () => {
    reponse.corps = "abc";
    const b = await f.octets("a.bin", v);
    expect(await b.text()).toBe("abc");
    expect(appels[0].route).toBe(`${R}/octets?chemin=a.bin&version=7&cote=avant`);
  });

  it("et se remplacent, au nom de l'humain, si le fichier n'a pas changé", async () => {
    const b = new Blob(["x"]);
    await f.remplacer("a.pdf", b, "e1");
    expect(appels).toMatchObject([{ route: `${R}/octets?chemin=a.pdf&base=e1&nom=Ada`, methode: "PUT", corps: b }]);
    expect(appels[0].entetes["content-type"]).toBe("application/octet-stream");
    reponse = { statut: 409, corps: "Le fichier a changé." };
    await expect(f.remplacer("a.pdf", b, "e1")).rejects.toThrow("Le fichier a changé.");
  });

  it("un document se prépare quand l'humain le demande", async () => {
    reponse.corps = '{"etat":"preparation","raison":null}';
    expect(await f.preparerDocument("a.docx", null)).toEqual({ etat: "preparation", raison: null });
    expect(appels).toMatchObject([{ route: `${R}/document/preparer?chemin=a.docx`, methode: "POST" }]);
    expect(f.adressePdf("a.docx", v, "e")).toBe(`${R}/document/pdf?chemin=a.docx&version=7&cote=avant&e=e`);
  });

  it("un lecteur vidéo, un PDF et un téléchargement ont leur adresse", () => {
    expect(f.adresse("a.mp4", null, "e")).toBe(`${R}/octets?chemin=a.mp4&e=e`);
    expect(f.adresse("a.mp4", v, "e")).toBe(`${R}/octets?chemin=a.mp4&version=7&cote=avant&e=e`);
    expect(f.avecJeton("a.mp4", null, "e")).toBe(`${R}/octets?chemin=a.mp4&e=e&token=jeton`);
    expect(f.telechargement("a.mp4", v)).toBe(`${R}/octets?chemin=a.mp4&version=7&cote=avant&telecharger=1&token=jeton`);
  });
});
