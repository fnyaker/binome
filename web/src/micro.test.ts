import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { appelee, ouvrirMicro } from "./micro";

// Le micro ouvert en continu, avec un faux navigateur : ce qu'on lui demande,
// ce qu'il rend, et surtout qu'il se ferme toujours.

class Piste {
  onended: (() => void) | null = null;
  stop = vi.fn();
}
class Contexte {
  static tous: Contexte[] = [];
  /** La fréquence du micro ; un contexte d'une autre fréquence est refusé. */
  static impose: number | null = null;
  static module: () => Promise<void> = async () => {};
  sampleRate: number;
  state = "suspended";
  source = { connect: vi.fn() };
  audioWorklet = { addModule: vi.fn(() => Contexte.module()) };
  resume = vi.fn(async () => void (this.state = "running"));
  close = vi.fn(async () => void (this.state = "closed"));
  constructor(options?: { sampleRate: number }) {
    this.sampleRate = options?.sampleRate ?? 48_000;
    Contexte.tous.push(this);
  }
  createMediaStreamSource = vi.fn((_: unknown) => {
    if (Contexte.impose !== null && Contexte.impose !== this.sampleRate) throw new DOMException("fréquences", "NotSupportedError");
    return this.source;
  });
}
class Noeud {
  static dernier: Noeud;
  port: { onmessage?: (e: { data: ArrayBuffer }) => void } = {};
  constructor(
    public ctx: Contexte,
    public nom: string,
    public options: unknown,
  ) {
    Noeud.dernier = this;
  }
}

let pistes: Piste[];
const getUserMedia = vi.fn(async (_: unknown) => ({ getTracks: () => pistes }));
beforeEach(() => {
  pistes = [new Piste(), new Piste()];
  Contexte.tous = [];
  Contexte.impose = null;
  Contexte.module = async () => {};
  getUserMedia.mockClear();
  vi.stubGlobal("AudioContext", Contexte);
  vi.stubGlobal("AudioWorkletNode", Noeud);
  vi.stubGlobal("navigator", { mediaDevices: { getUserMedia } });
});
afterEach(() => void vi.unstubAllGlobals());

it("aucune dictée n'est demandée au départ", () => expect(appelee()).toBe(false));

describe("le micro ouvert en continu", () => {
  it("nettoie le son, le prend à 16 kHz et le rend tel quel", async () => {
    const sons: ArrayBuffer[] = [];
    const m = await ouvrirMicro((s) => sons.push(s), () => {});
    expect(getUserMedia).toHaveBeenCalledExactlyOnceWith({
      audio: { noiseSuppression: true, echoCancellation: true, autoGainControl: true },
    });
    expect(m.frequence).toBe(16_000);
    const [ctx] = Contexte.tous;
    expect(ctx.audioWorklet.addModule).toHaveBeenCalledExactlyOnceWith("/micro.js");
    expect(Noeud.dernier).toMatchObject({ ctx, nom: "micro", options: { numberOfOutputs: 0 } });
    expect(ctx.source.connect).toHaveBeenCalledExactlyOnceWith(Noeud.dernier);
    expect(ctx.resume).toHaveBeenCalledOnce();
    const son = new ArrayBuffer(4);
    Noeud.dernier.port.onmessage!({ data: son });
    expect(sons).toEqual([son]);
  });

  it("prend la fréquence du micro quand le navigateur l'impose (Firefox)", async () => {
    Contexte.impose = 48_000;
    const m = await ouvrirMicro(() => {}, () => {});
    expect(m.frequence).toBe(48_000);
    expect(Contexte.tous).toHaveLength(2);
    expect(Contexte.tous[0].close).toHaveBeenCalledOnce();
    expect(Contexte.tous[1].close).not.toHaveBeenCalled();
  });

  it("prévient quand le micro s'arrête seul, pas quand on le ferme", async () => {
    const perdu = vi.fn();
    const m = await ouvrirMicro(() => {}, perdu);
    pistes[1].onended!();
    expect(perdu).toHaveBeenCalledOnce();
    m.fermer();
    for (const p of pistes) {
      expect(p.onended).toBeNull();
      expect(p.stop).toHaveBeenCalledOnce();
    }
    // Fermer deux fois : le contexte ne se ferme qu'une.
    m.fermer();
    expect(Contexte.tous[0].close).toHaveBeenCalledOnce();
  });

  it("rend le micro si le son ne peut pas être lu", async () => {
    Contexte.module = async () => {
      throw new Error("module");
    };
    await expect(ouvrirMicro(() => {}, () => {})).rejects.toThrow("module");
    for (const p of pistes) expect(p.stop).toHaveBeenCalledOnce();
    expect(Contexte.tous[0].close).toHaveBeenCalledOnce();
  });

  it("rend le micro même sans contexte de son", async () => {
    vi.stubGlobal(
      "AudioContext",
      class {
        constructor() {
          throw new Error("trop de contextes");
        }
      },
    );
    await expect(ouvrirMicro(() => {}, () => {})).rejects.toThrow("trop de contextes");
    for (const p of pistes) expect(p.stop).toHaveBeenCalledOnce();
  });

  it("dit pourquoi le micro est refusé", async () => {
    getUserMedia.mockRejectedValueOnce(new DOMException("non", "NotAllowedError"));
    await expect(ouvrirMicro(() => {}, () => {})).rejects.toMatchObject({ name: "NotAllowedError" });
    expect(Contexte.tous).toEqual([]);
  });
});
