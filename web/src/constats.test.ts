import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type Constat, type RapportCode, bilanConstats, placer, suivreConstats } from "./constats";

const constat = (c: Partial<Constat> = {}): Constat => ({
  ligne: 2,
  colonne: 3,
  finLigne: 2,
  finColonne: 6,
  gravite: "erreur",
  texte: "Nom inconnu.",
  source: "Pyright",
  ...c,
});

describe("les remarques d'un serveur de langage", () => {
  it("se placent dans le texte de l'éditeur", () => {
    const texte = "un\ndeux trois\n";
    expect(placer([constat()], texte)).toEqual([{ from: 5, to: 8, severity: "error", message: "Nom inconnu.", source: "Pyright" }]);
    // Un texte plus court que prévu ne les perd pas, et ne casse rien.
    expect(placer([constat({ ligne: 9, finLigne: 12 })], texte)[0]).toMatchObject({ from: 14, to: 14 });
    expect(placer([constat({ colonne: 99, finColonne: 1 })], texte)[0]).toMatchObject({ from: 13, to: 13 });
    expect(placer([constat({ ligne: 1, colonne: 1, finLigne: 3, finColonne: 1 })], texte)[0]).toMatchObject({ from: 0, to: 14 });
    const gravites = (["avertissement", "info", "indice"] as const).map((gravite) => placer([constat({ gravite })], texte)[0].severity);
    expect(gravites).toEqual(["warning", "info", "hint"]);
  });

  it("jusqu'au bout de la dernière ligne, sans la dépasser", () => {
    const sur = (colonne: number) => placer([constat({ ligne: 2, colonne, finLigne: 2, finColonne: colonne })], "un\ndeux")[0].from;
    expect([sur(2), sur(5), sur(9)]).toEqual([4, 7, 7]);
  });

  it("se comptent en une ligne", () => {
    const e = constat();
    const a = constat({ gravite: "avertissement" });
    expect(bilanConstats([])).toBe("Rien à signaler");
    expect(bilanConstats([e])).toBe("1 erreur");
    expect(bilanConstats([e, a, e])).toBe("2 erreurs, 1 avertissement");
    expect(bilanConstats([a, a, constat({ gravite: "info" })])).toBe("2 avertissements, 1 remarque");
    expect(bilanConstats([constat({ gravite: "indice" }), constat({ gravite: "info" })])).toBe("2 remarques");
  });
});

describe("attendre la fin de l'analyse", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());
  const rapport = (etat: RapportCode["etat"]): RapportCode => ({
    chemin: "a.py",
    etat,
    raison: null,
    empreinte: "x",
    constats: [],
  });

  it("redemande tant que le serveur lit", async () => {
    const etats: RapportCode["etat"][] = ["analyse", "analyse", "pret"];
    const lire = vi.fn(async () => rapport(etats.shift()!));
    const vus: (string | undefined)[] = [];
    suivreConstats(lire, (r) => vus.push(r?.etat));
    await vi.advanceTimersByTimeAsync(0);
    expect(vus).toEqual(["analyse"]);
    await vi.advanceTimersByTimeAsync(1999);
    expect(lire).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(vus).toEqual(["analyse", "analyse"]);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(vus).toEqual(["analyse", "analyse", "pret"]);
    expect(lire).toHaveBeenCalledTimes(3);
  });

  it("finit par renoncer, et s'arrête quand on le lui dit", async () => {
    const lire = vi.fn(async () => rapport("analyse"));
    const arreter = suivreConstats(lire, () => {});
    await vi.advanceTimersByTimeAsync(600_000);
    expect(lire).toHaveBeenCalledTimes(60);
    arreter();
    const poser = vi.fn();
    suivreConstats(lire, poser)();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(poser).not.toHaveBeenCalled();
    expect(lire).toHaveBeenCalledTimes(61);
  });

  it("ne redemande plus une fois arrêté entre deux questions", async () => {
    const lire = vi.fn(async () => rapport("analyse"));
    const arreter = suivreConstats(lire, () => {});
    await vi.advanceTimersByTimeAsync(0);
    arreter();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(lire).toHaveBeenCalledTimes(1);
  });

  it("se tait si le moteur ne répond pas", async () => {
    const poser = vi.fn();
    suivreConstats(() => Promise.reject(new Error("coupé")), poser);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(poser.mock.calls).toEqual([[null]]);
  });
});
