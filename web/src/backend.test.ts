import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  DEPART_BACKEND,
  type PhaseBackend,
  SIGNE_MS,
  avecBackend,
  backendDuManifeste,
  backendEnDefaut,
  faireSigne,
  libelleBackend,
  marqueBackend,
  suivreBackend,
} from "./backend";

describe("l'état du back-end", () => {
  it("se dit en mots, et l'en-tête se tait quand tout va bien", () => {
    const phases: PhaseBackend[] = ["arrete", "accord", "preparation", "marche", "echec", "refuse"];
    expect(phases.map((phase) => libelleBackend({ phase }))).toEqual([
      "Back-end : arrêté",
      "Back-end : attend ton accord",
      "Back-end : démarre…",
      "Back-end : en marche",
      "Back-end : en échec",
      "Back-end : droits refusés",
    ]);
    expect(phases.map((phase) => marqueBackend({ phase }) !== null)).toEqual([false, true, true, false, true, true]);
    expect(marqueBackend({ phase: "arrete", raison: "à la main" })).toBe("Back-end : arrêté");
    expect(marqueBackend(null)).toBeNull();
    expect(phases.filter((phase) => backendEnDefaut({ phase }))).toEqual(["echec", "refuse"]);
  });
});

describe("le back-end du manifeste", () => {
  it("se lit, langage ou image", () => {
    const lu = (backend: unknown) => backendDuManifeste(JSON.stringify({ backend }));
    expect(lu({ langage: "javascript" })).toEqual({ langage: "javascript" });
    expect(lu({ langage: "python" })).toEqual({ langage: "python" });
    expect(lu({})).toEqual({ langage: "python" });
    expect(lu({ image: "debian:13" })).toEqual({ image: "debian:13" });
    expect([lu(null), lu("python"), lu(undefined)]).toEqual([null, null, null]);
    expect(["", "{", "null", "[]", "3"].map(backendDuManifeste)).toEqual([null, null, null, null, null]);
  });

  it("s'ajoute sans toucher au reste", () => {
    expect(avecBackend('{"lit":["n1"]}', "python")).toBe(
      JSON.stringify({ lit: ["n1"], backend: { langage: "python" } }, null, 2),
    );
    expect(JSON.parse(avecBackend("", "javascript")!)).toEqual({ backend: { langage: "javascript" } });
    expect(["{", "null", "[]", "3"].map((m) => avecBackend(m, "python"))).toEqual([null, null, null, null]);
  });

  it("commence par une fonction qui se laisse appeler", () => {
    for (const depart of Object.values(DEPART_BACKEND)) expect(depart).toContain('binome.backend.appeler("calculer"');
    expect(DEPART_BACKEND.python).toContain('@binome.repondre_a("calculer")');
    expect(DEPART_BACKEND.javascript).toContain('binome.repondreA("calculer"');
  });
});

describe("faire signe", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  it("tout de suite puis régulièrement, tant que la page se voit", () => {
    let visible = true;
    const signe = vi.fn();
    const fin = faireSigne(signe, () => visible);
    expect(signe).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(SIGNE_MS);
    expect(signe).toHaveBeenCalledTimes(2);
    visible = false;
    vi.advanceTimersByTime(SIGNE_MS);
    expect(signe).toHaveBeenCalledTimes(2);
    visible = true;
    vi.advanceTimersByTime(SIGNE_MS);
    expect(signe).toHaveBeenCalledTimes(3);
    fin();
    vi.advanceTimersByTime(3 * SIGNE_MS);
    expect(signe).toHaveBeenCalledTimes(3);
  });
});

describe("suivre l'état", () => {
  it("prend les messages, et les réponses qu'aucun message n'a dépassées", async () => {
    const poser = vi.fn();
    const suivi = suivreBackend(poser);
    await suivi.reponse(Promise.resolve({ etat: { phase: "marche" }, journal: "" }));
    expect(poser.mock.calls).toEqual([[{ phase: "marche" }]]);
    let repondre!: (v: { etat: { phase: "preparation" }; journal: string }) => void;
    const lente = suivi.reponse(new Promise((r) => (repondre = r)));
    suivi.message({ phase: "accord" });
    repondre({ etat: { phase: "preparation" }, journal: "" });
    await lente;
    await suivi.reponse(Promise.reject(new Error("hors ligne")));
    suivi.message(null);
    expect(poser.mock.calls.slice(1)).toEqual([[{ phase: "accord" }], [null]]);
  });
});
