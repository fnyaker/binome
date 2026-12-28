import { afterEach, describe, expect, it, vi } from "vitest";

import { api } from "./api";
import { ETATS, type Point, bilan, parGroupe, rapport, redetecter } from "./diagnostic";

const point = (nom: string, etat: Point["etat"], plus: Partial<Point> = {}): Point => ({ groupe: "Outils", nom, etat, detail: "vu", ...plus });

afterEach(() => vi.restoreAllMocks());

describe("le diagnostic", () => {
  it("range les points par sujet, dans l'ordre", () => {
    const [a, b, c] = [point("a", "bon"), point("b", "bon", { groupe: "Voix" }), point("c", "bon")];
    expect(parGroupe([a, b, c])).toEqual([["Outils", [a, c]], ["Voix", [b]]]);
  });

  it("nomme chaque état, avec sa couleur", () => {
    expect(ETATS).toEqual({
      bon: { nom: "Marche", classe: "ready" },
      absent: { nom: "Absent", classe: "" },
      probleme: { nom: "Problème", classe: "failed" },
    });
  });

  it("ne compte que les problèmes", () => {
    const p = point("p", "probleme");
    expect(bilan([point("a", "absent"), point("b", "bon")])).toBe("Rien ne bloque Binome sur ce PC.");
    expect(bilan([p, point("a", "absent")])).toBe("1 point demande ton attention.");
    expect(bilan([p, p])).toBe("2 points demandent ton attention.");
  });

  it("écrit un rapport à coller", () => {
    const points = [point("Git", "bon"), point("Micro", "absent", { groupe: "Voix", cause: "Pas de modèle.", faire: "Installe-le." })];
    expect(rapport({ version: "1.0", systeme: "Arch (x86_64)", points })).toBe(
      ["Binome 1.0, Arch (x86_64)", "", "Outils", "- Git : marche, vu", "", "Voix", "- Micro : absent, vu", "  Cause : Pas de modèle."].join("\n"),
    );
  });

  it("attend la fin de la détection, sans attendre toujours", async () => {
    const scan = vi.spyOn(api, "scanHarnesses").mockResolvedValue(undefined);
    const harness = (state: string) => ({ harnesses: [{ status: { state } }], scanning: false }) as never;
    const lire = vi.spyOn(api, "harnesses");
    lire.mockResolvedValueOnce({ harnesses: [], scanning: true } as never).mockResolvedValueOnce(harness("connecting")).mockResolvedValueOnce(harness("ready"));
    const attendre = vi.fn(async () => {});
    await redetecter(attendre);
    expect(scan).toHaveBeenCalledOnce();
    expect(attendre.mock.calls).toEqual([[500], [500]]);
    lire.mockResolvedValue(harness("connecting"));
    attendre.mockClear();
    await redetecter(attendre);
    expect(attendre).toHaveBeenCalledTimes(120);
  });

  it("attend tant qu'un seul agent se connecte, une demi-seconde à la fois", async () => {
    vi.useFakeTimers();
    vi.spyOn(api, "scanHarnesses").mockResolvedValue(undefined);
    const lu = (...etats: string[]) => ({ harnesses: etats.map((state) => ({ status: { state } })), scanning: false }) as never;
    const lire = vi.spyOn(api, "harnesses").mockResolvedValueOnce(lu("ready", "connecting")).mockResolvedValue(lu("ready"));
    const fini = redetecter();
    await vi.advanceTimersByTimeAsync(499);
    expect(lire).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1);
    await fini;
    expect(lire).toHaveBeenCalledTimes(2);
    vi.useRealTimers();
  });
});
