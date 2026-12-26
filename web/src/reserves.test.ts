import { afterEach, describe, expect, it, vi } from "vitest";
import { createRoot } from "solid-js";

import type { EvenementCode } from "./code";
import { type Reserve, phraseReserve, reserveDe, suivreReserves } from "./reserves";
import type { ProjectSync } from "./sync";

const r = (chemin: string, pourquoi = ""): Reserve => ({ chemin, agent: "a1", nom: "Ada", pourquoi, depuis: "" });

describe("une réservation", () => {
  it("tient un fichier, ou tout un dossier", () => {
    const l = [r("src"), r("a.txt")];
    expect(reserveDe(l, "src")).toBe(l[0]);
    expect(reserveDe(l, "src/b/c.rs")).toBe(l[0]);
    expect(reserveDe(l, "a.txt")).toBe(l[1]);
    expect(reserveDe(l, "srcs")).toBeUndefined();
    expect(reserveDe(l, "b/src")).toBeUndefined();
  });
  it("dit qui, et pourquoi s'il le sait", () => {
    expect(phraseReserve(r("a"))).toBe("Réservé par Ada");
    expect(phraseReserve(r("a", "refonte"))).toBe("Réservé par Ada : refonte");
  });
});

describe("suivre les réservations", () => {
  afterEach(() => vi.unstubAllGlobals());
  const suivre = () => {
    let dire!: (e: Partial<EvenementCode>) => void;
    const partir = vi.fn();
    const sync = { projectId: "p1", surCode: (f: typeof dire) => ((dire = f), partir) } as unknown as ProjectSync;
    return createRoot((fin) => ({ ...suivreReserves(sync), dire: (e: Partial<EvenementCode>) => dire(e), fin, partir }));
  };

  it("les relit quand elles changent, et garde les dernières si la lecture échoue", async () => {
    const rendre = vi.fn(async () => new Response(JSON.stringify([r("a")])));
    vi.stubGlobal("fetch", rendre);
    const s = suivre();
    expect(s.liste()).toEqual([]);
    await vi.waitFor(() => expect(s.liste()).toEqual([r("a")]));
    s.dire({ fichiers: ["x"] });
    expect(rendre).toHaveBeenCalledTimes(1);
    rendre.mockImplementation(async () => new Response("non", { status: 500 }));
    s.dire({ fichiers: [], reserves: true });
    await vi.waitFor(() => expect(rendre).toHaveBeenCalledTimes(2));
    expect(s.liste()).toEqual([r("a")]);
    rendre.mockImplementation(async () => new Response("[]"));
    s.dire({ fichiers: null });
    await vi.waitFor(() => expect(s.liste()).toEqual([]));
    s.fin();
    expect(s.partir).toHaveBeenCalled();
  });

  it("se libèrent d'un geste", async () => {
    const demande = vi.fn(async (_: string, __?: RequestInit) => new Response("[]"));
    vi.stubGlobal("fetch", demande);
    const s = suivre();
    await s.liberer(r("a"));
    const [url, options] = demande.mock.calls.at(-1)!;
    expect(url).toContain("/reserves");
    expect(options?.method).not.toBe("GET");
    expect(demande).toHaveBeenCalledTimes(2);
    s.fin();
  });

  it("ne garde que la dernière lecture demandée", async () => {
    const reponses: ((r: Response) => void)[] = [];
    vi.stubGlobal("fetch", () => new Promise((ok) => reponses.push(ok)));
    const s = suivre();
    s.dire({ fichiers: null });
    reponses[1](new Response(JSON.stringify([r("neuf")])));
    await vi.waitFor(() => expect(s.liste()).toEqual([r("neuf")]));
    reponses[0](new Response(JSON.stringify([r("vieux")])));
    await new Promise((ok) => setTimeout(ok, 5));
    expect(s.liste()).toEqual([r("neuf")]);
    s.fin();
  });
});
