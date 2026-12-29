import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type Bilan, type Importe, SERVICES, debutAvant, debutPour, direBilan, direService, historiqueApi, nomService } from "./historique";

const appels: { route: string; methode: string; corps: unknown }[] = [];
let reponse: (route: string) => Response;

beforeEach(() => {
  appels.length = 0;
  reponse = () => new Response("[]");
  vi.stubGlobal("fetch", async (route: string, init: RequestInit) => {
    appels.push({ route, methode: init.method!, corps: init.body });
    return reponse(route);
  });
});
afterEach(() => vi.unstubAllGlobals());

const h = historiqueApi("p 1");
const R = "/api/projects/p%201/historique";
const bilan = (plus: Partial<Bilan> = {}): Bilan => ({ neuves: 0, misesAJour: 0, connues: 0, vides: 0, illisibles: 0, ...plus });

describe("les routes de docs/historique.md", () => {
  it.each<[string, () => Promise<unknown>, string, string, unknown]>([
    ["ce qui est importé", () => h.services(), "GET", "", undefined],
    ["la liste", () => h.liste(50), "GET", "/conversations?apres=50", undefined],
    ["une conversation", () => h.lire("7", 101), "GET", "/conversations/7?de=101", undefined],
    ["ouvrir aux agents", () => h.ouvrirAuxAgents("claude", true), "PUT", "/services/claude", '{"agents":true}'],
    ["effacer", () => h.effacer("chatgpt"), "DELETE", "/services/chatgpt", undefined],
  ])("%s", async (_, agir, methode, route, corps) => {
    await agir();
    expect(appels).toEqual([{ route: R + route, methode, corps }]);
  });

  it("envoie chaque fichier tel quel, et additionne", async () => {
    reponse = () => new Response(JSON.stringify(bilan({ neuves: 2, vides: 1 })));
    const [a, b] = [new File(["a"], "a.zip"), new File(["b"], "b.zip")];
    expect(await h.importer([a, b])).toEqual({ bilan: bilan({ neuves: 4, vides: 2 }), echecs: [] });
    expect(appels).toEqual([a, b].map((corps) => ({ route: R, methode: "POST", corps })));
  });

  it("un fichier refusé se nomme et n'arrête pas les autres", async () => {
    let n = 0;
    reponse = () => (n++ === 0 ? new Response("Abîmé.", { status: 400 }) : new Response(JSON.stringify(bilan({ connues: 1 }))));
    const gros = Object.defineProperty(new File([], "gros.zip"), "size", { value: 2 * 1024 ** 3 + 1 });
    const r = await h.importer([new File([], "a.zip"), gros, new File([], "b.zip")]);
    expect(r.bilan).toEqual(bilan({ connues: 1 }));
    expect(r.echecs[0]).toBe("a.zip : Abîmé.");
    expect(r.echecs[1]).toMatch(/^gros\.zip : Plus de 2 Go : décompresse/);
    expect(appels).toHaveLength(2);
    const juste = Object.defineProperty(new File([], "juste.zip"), "size", { value: 2 * 1024 ** 3 });
    expect((await h.importer([juste])).echecs).toEqual([]);
  });
});

describe("ce qui se dit", () => {
  it("le bilan ne parle que de ce qui compte", () => {
    expect(direBilan(bilan({ neuves: 12, misesAJour: 3, connues: 4, vides: 9, illisibles: 2 }))).toBe("12 conversations en plus, 3 à jour, 4 déjà là, 2 illisibles.");
    expect(direBilan(bilan({ neuves: 1 }))).toBe("1 conversation en plus.");
    expect(direBilan(bilan({ vides: 3 }))).toBe("");
  });
  it("un service : combien, et de quand à quand", () => {
    const i: Importe = { service: "claude", importe: "", agents: false, conversations: 1, messages: 2, du: "2023-03-15T12:00:00Z", au: "2023-03-20T12:00:00Z" };
    expect(direService(i)).toBe("1 conversation, mars 2023");
    expect(direService({ ...i, conversations: 2, au: "2026-06-15T12:00:00Z" })).toBe("2 conversations, de mars 2023 à juin 2026");
    expect(direService({ ...i, du: "" })).toBe("1 conversation");
    expect(direService({ ...i, au: "" })).toBe("1 conversation");
    expect([nomService("chatgpt"), nomService("claude")]).toEqual(["ChatGPT", "Claude"]);
  });
  it("chaque service dit où demander son archive, chez lui", () => {
    const [g, c] = SERVICES;
    expect([g.chemin, c.chemin]).toEqual([expect.stringMatching(/^Paramètres, .*Exporter les données/), expect.stringMatching(/^Paramètres, .*sur un ordinateur\.$/)]);
    expect(new URL(g.aide).host).toBe("help.openai.com");
    expect(new URL(c.aide).host).toBe("support.claude.com");
  });
  it("une page montre le message cherché et ce qui le précède", () => {
    expect([1, 6, 7, 200].map(debutPour)).toEqual([1, 1, 2, 195]);
    expect([2, 101, 195].map(debutAvant)).toEqual([1, 1, 95]);
  });
});
