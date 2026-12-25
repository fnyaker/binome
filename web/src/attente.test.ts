import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type Dictee, garder, jeter, lister, vider } from "./attente";

/** Un faux cache du navigateur : même forme, en mémoire. */
let boites: Map<string, Map<string, Response>>;
let file: Promise<unknown>;

beforeEach(() => {
  boites = new Map();
  file = Promise.resolve();
  vi.stubGlobal("caches", {
    open: async (nom: string) => {
      if (!boites.has(nom)) boites.set(nom, new Map());
      const b = boites.get(nom)!;
      return {
        put: async (cle: string, r: Response) => void b.set(`http://pc${cle}`, r),
        keys: async () => [...b.keys()].map((url) => ({ url })),
        match: async ({ url }: { url: string }) => b.get(url)!.clone(),
        delete: async (cle: string) => b.delete(`http://pc${cle}`),
      };
    },
  });
  vi.stubGlobal("navigator", {
    locks: {
      request: (nom: string, f: () => Promise<void>) => {
        expect(nom).toBe("binome-dictees");
        const suite = file.then(f);
        file = suite.catch(() => {});
        return suite;
      },
    },
  });
});
afterEach(() => vi.unstubAllGlobals());

const son = (t: string) => new Response(t).blob();
const textes = async (l: Dictee[]) => Promise.all(l.map((d) => new Response(d.son).text()));

describe("dictées gardées sur l'appareil", () => {
  it("se relisent par projet, dans l'ordre, jusqu'à ce qu'on les jette", async () => {
    const un = await garder("p/1", await son("un"));
    await garder("p", await son("autre"));
    await garder("p/1", await son("deux"));
    expect(un).toMatch(/^\/dictees\/p%2F1\/[0-9a-f-]{36}$/);
    expect([...boites.keys()]).toEqual(["binome-dictees"]);
    expect(await textes(await lister("p/1"))).toEqual(["un", "deux"]);
    expect(await textes(await lister("p"))).toEqual(["autre"]);
    await jeter(un);
    expect(await textes(await lister("p/1"))).toEqual(["deux"]);
  });

  it("ne sont traitées qu'une fois, même par deux onglets", async () => {
    await garder("p", await son("un"));
    await garder("p", await son("deux"));
    const vues: string[] = [];
    const traiter = async (d: Dictee) => {
      vues.push(await new Response(d.son).text());
      await jeter(d.cle);
    };
    await Promise.all([vider("p", traiter), vider("p", traiter)]);
    expect(vues).toEqual(["un", "deux"]);
    expect(await lister("p")).toEqual([]);
  });

  it("restent si leur envoi échoue, et la suite attend", async () => {
    await garder("p", await son("un"));
    await garder("p", await son("deux"));
    const traiter = vi.fn(async () => {
      throw new TypeError("réseau");
    });
    await expect(vider("p", traiter)).rejects.toThrow("réseau");
    expect(traiter).toHaveBeenCalledOnce();
    expect(await lister("p")).toHaveLength(2);
  });
});
