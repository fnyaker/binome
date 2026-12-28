import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

// Le haut-parleur, avec un faux navigateur : il joue jusqu'au bout, se tait
// quand on le lui demande, et dit quand le navigateur refuse le son.

class Source {
  buffer: unknown = null;
  onended: (() => void) | null = null;
  connect = vi.fn();
  start = vi.fn();
  stop = vi.fn();
}
class Contexte {
  static tous: Contexte[] = [];
  static permis = true;
  state = "suspended";
  destination = {};
  sources: Source[] = [];
  resume = vi.fn(() => {
    if (!Contexte.permis) return new Promise<void>(() => {});
    this.state = "running";
    return Promise.resolve();
  });
  decodeAudioData = vi.fn(async (son: ArrayBuffer) => ({ lu: son }));
  constructor() {
    Contexte.tous.push(this);
  }
  createBufferSource() {
    const s = new Source();
    this.sources.push(s);
    return s;
  }
}

let hp: typeof import("./hautParleur");
beforeEach(async () => {
  Contexte.tous = [];
  Contexte.permis = true;
  vi.stubGlobal("AudioContext", Contexte);
  vi.resetModules();
  hp = await import("./hautParleur");
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("jouer un son", () => {
  it("attend la fin du son, et garde le même haut-parleur", async () => {
    const son = new ArrayBuffer(4);
    const fini = vi.fn();
    const lecture = hp.jouer(son, new AbortController().signal).then(fini);
    await vi.waitFor(() => expect(Contexte.tous[0]?.sources[0]?.start).toHaveBeenCalledOnce());
    const [ctx] = Contexte.tous;
    const [source] = ctx.sources;
    expect(source.buffer).toEqual({ lu: son });
    expect(source.connect).toHaveBeenCalledExactlyOnceWith(ctx.destination);
    expect(fini).not.toHaveBeenCalled();
    source.onended!();
    await lecture;
    expect(source.stop).not.toHaveBeenCalled();

    expect(await hp.ouvrirHautParleur()).toBe(ctx);
    expect(ctx.resume).toHaveBeenCalledOnce();
    expect(Contexte.tous).toHaveLength(1);
  });

  it("se tait dès l'abandon", async () => {
    const stop = new AbortController();
    const lecture = hp.jouer(new ArrayBuffer(4), stop.signal);
    await vi.waitFor(() => expect(Contexte.tous[0]?.sources[0]?.start).toHaveBeenCalledOnce());
    stop.abort();
    await lecture;
    expect(Contexte.tous[0].sources[0].stop).toHaveBeenCalledOnce();
  });

  it("ne commence pas un son abandonné pendant qu'il se décode", async () => {
    const stop = new AbortController();
    stop.abort();
    await hp.jouer(new ArrayBuffer(4), stop.signal);
    expect(Contexte.tous[0].sources).toEqual([]);
  });

  it("dit que le navigateur bloque le son, puis joue une fois permis", async () => {
    vi.useFakeTimers();
    expect(hp.SON_BLOQUE).toMatch(/^Le navigateur bloque le son .* appuie sur « Lire »/);
    Contexte.permis = false;
    const refus = expect(hp.ouvrirHautParleur()).rejects.toThrow(hp.SON_BLOQUE);
    await vi.advanceTimersByTimeAsync(999);
    expect(vi.getTimerCount()).toBe(1);
    await vi.advanceTimersByTimeAsync(1);
    await refus;
    Contexte.permis = true;
    expect(await hp.ouvrirHautParleur()).toBe(Contexte.tous[0]);
    expect(vi.getTimerCount()).toBe(0);
  });
});
