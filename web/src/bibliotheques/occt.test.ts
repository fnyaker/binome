import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { lecteur } from "./occt";

class FauxOuvrier {
  static tous: FauxOuvrier[] = [];
  recu: unknown[] = [];
  fini = false;
  onmessage?: (e: { data: unknown }) => void;
  onerror?: (e: { message: string }) => void;
  constructor(public adresse: string) {
    FauxOuvrier.tous.push(this);
  }
  postMessage(m: unknown) {
    this.recu.push(m);
  }
  terminate() {
    this.fini = true;
  }
}
const WASM = new ArrayBuffer(4);
const octets = new ArrayBuffer(2);
const blobs: Blob[] = [];
const oublier = vi.fn();
let reponse = { ok: true, arrayBuffer: async () => WASM };
const chercher = vi.fn(async (_: string) => reponse);
const calme = () => new Promise((r) => setTimeout(r));

beforeEach(() => {
  FauxOuvrier.tous = [];
  blobs.length = 0;
  oublier.mockClear();
  chercher.mockClear();
  reponse = { ok: true, arrayBuffer: async () => WASM };
  vi.stubGlobal("Worker", FauxOuvrier);
  vi.stubGlobal("fetch", chercher);
  URL.createObjectURL = (b) => `blob:${blobs.push(b as Blob)}`;
  URL.revokeObjectURL = oublier;
});
afterEach(() => vi.unstubAllGlobals());

describe("OpenCascade dans son ouvrier", () => {
  it("lui confie le fichier, rend sa réponse et l'arrête", async () => {
    const lire = lecteur();
    const p = lire("Step", octets);
    await calme();
    const [o] = FauxOuvrier.tous;
    expect(o.adresse).toBe("blob:1");
    expect(blobs[0].type).toBe("text/javascript");
    const racine = `${location.origin}/bibliotheques/`;
    expect(chercher).toHaveBeenCalledWith(`${racine}occt-import-js.wasm`);
    expect(o.recu).toEqual([{ racine, wasm: WASM, octets, sorte: "Step" }]);
    expect(o.fini).toBe(false);
    o.onmessage?.({ data: { resultat: { success: true } } });
    expect(await p).toEqual({ success: true });
    expect(o.fini).toBe(true);
    expect(oublier).toHaveBeenCalledWith("blob:1");
    // Le moteur ne se télécharge qu'une fois.
    const q = lire("Iges", octets);
    await calme();
    FauxOuvrier.tous[1].onmessage?.({ data: { resultat: 2 } });
    expect(await q).toBe(2);
    expect(chercher).toHaveBeenCalledTimes(1);
  });

  it("dit pourquoi il s'est arrêté", async () => {
    const lire = lecteur("/x/");
    const p = lire("Step", octets);
    FauxOuvrier.tous[0].onmessage?.({ data: { erreur: "mémoire" } });
    await expect(p).rejects.toEqual(new Error("OpenCascade s'est arrêté : mémoire"));
    const q = lire("Step", octets);
    FauxOuvrier.tous[1].onerror?.({ message: "refusé" });
    await expect(q).rejects.toEqual(new Error("OpenCascade s'est arrêté : refusé"));
    expect(FauxOuvrier.tous.map((o) => o.fini)).toEqual([true, true]);
  });

  it("parle la langue de la page", async () => {
    document.documentElement.lang = "en";
    try {
      const p = lecteur("/x/")("Step", octets);
      FauxOuvrier.tous[0].onmessage?.({ data: { erreur: "memory" } });
      await expect(p).rejects.toEqual(new Error("OpenCascade stopped: memory"));
    } finally {
      document.documentElement.lang = "";
    }
  });

  it("réessaie quand le moteur ne s'est pas chargé", async () => {
    const lire = lecteur("/x/");
    reponse = { ...reponse, ok: false };
    await expect(lire("Step", octets)).rejects.toThrow("OpenCascade ne se charge pas.");
    reponse = { ...reponse, ok: true };
    const p = lire("Step", octets);
    await calme();
    FauxOuvrier.tous[1].onmessage?.({ data: { resultat: 1 } });
    expect(await p).toBe(1);
  });

  it("abandonne la lecture d'avant", async () => {
    const lire = lecteur("/x/");
    const p = lire("Step", octets);
    const q = lire("Step", octets);
    await expect(p).rejects.toThrow("Une lecture plus récente a pris la place.");
    expect(FauxOuvrier.tous.map((o) => o.fini)).toEqual([true, false]);
    FauxOuvrier.tous[1].onmessage?.({ data: { resultat: 1 } });
    expect(await q).toBe(1);
  });

  it("le code de l'ouvrier lit et répond, ou dit l'erreur", async () => {
    void lecteur("/x/")("Brep", octets).catch(() => {});
    const code = await new Promise<string>((ok) => {
      const l = new FileReader();
      l.onload = () => ok(l.result as string);
      l.readAsText(blobs[0]);
    });
    const jouer = async (moteur: (o: unknown) => unknown) => {
      const dits: unknown[] = [];
      const charge: string[] = [];
      const f = new Function("importScripts", "occtimportjs", "postMessage", `let onmessage; ${code} return onmessage;`)(
        (u: string) => charge.push(u),
        moteur,
        (m: unknown) => dits.push(m),
      );
      await f({ data: { racine: "/x/", wasm: WASM, octets, sorte: "Brep" } });
      return { dits, charge };
    };
    const lu = await jouer(async (o) => ({ ReadBrepFile: (b: Uint8Array, r: null) => [o, b.length, r] }));
    expect(lu).toEqual({ dits: [{ resultat: [{ wasmBinary: WASM }, 2, null] }], charge: ["/x/occt-import-js.js"] });
    const dit = async (e: unknown) => (await jouer(() => Promise.reject(e))).dits;
    expect(await dit(new Error("plein"))).toEqual([{ erreur: "plein" }]);
    expect(await dit("abandon")).toEqual([{ erreur: "abandon" }]);
  });
});
