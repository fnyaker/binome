import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const droits = (oui: boolean) => ({ surLaMachine: oui, proprietaire: oui, reglages: oui, terminal: oui });

/** Un module neuf : ce qu'il sait ne passe pas d'un essai à l'autre. */
async function neuf(protocol: string, reponse: () => Promise<Response>) {
  vi.resetModules();
  vi.stubGlobal("location", { protocol, hash: "", pathname: "/", search: "" });
  const appel = vi.fn(async (_u: string) => reponse());
  vi.stubGlobal("fetch", appel);
  return { ...(await import("./moi")), ...(await import("solid-js")), appel };
}

beforeEach(() => localStorage.clear());
afterEach(() => vi.unstubAllGlobals());

describe("ce que cet appareil peut faire", () => {
  it("avant la réponse du moteur : tout sur la machine, rien de loin", async () => {
    const jamais = () => new Promise<Response>(() => {});
    expect((await neuf("http:", jamais)).moi()).toEqual(droits(true));
    expect((await neuf("https:", jamais)).moi()).toEqual(droits(false));
  });

  it("vient ensuite du moteur, et reste si le moteur ne répond pas", async () => {
    const sien = { surLaMachine: false, proprietaire: true, reglages: true, terminal: true };
    let reponse = async () => Response.json(sien);
    const { moi, relireMoi, appel } = await neuf("https:", () => reponse());
    await relireMoi();
    expect(appel.mock.calls[0][0]).toBe("/api/moi");
    expect(moi()).toEqual(sien);
    reponse = async () => Promise.reject(new TypeError("réseau"));
    await relireMoi();
    expect(moi()).toEqual(sien);
  });

  it("ne redessine rien quand rien n'a changé, et suit le retour sur la page", async () => {
    let dit = droits(false);
    const { moi, suivreMoi, createEffect, createRoot, appel } = await neuf("https:", async () => Response.json(dit));
    let vues = 0;
    const fin = createRoot((fin) => {
      createEffect(() => {
        moi();
        vues++;
      });
      suivreMoi();
      return fin;
    });
    await vi.waitFor(() => expect(appel).toHaveBeenCalledTimes(1));
    await new Promise((r) => setTimeout(r, 5));
    expect(vues).toBe(1);
    dit = { ...dit, proprietaire: true };
    window.dispatchEvent(new Event("focus"));
    await vi.waitFor(() => expect(moi().proprietaire).toBe(true));
    expect(vues).toBe(2);
    fin();
    window.dispatchEvent(new Event("focus"));
    expect(appel).toHaveBeenCalledTimes(2);
  });
});
