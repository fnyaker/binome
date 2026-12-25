// @vitest-environment node
import { afterEach, describe, expect, it, vi } from "vitest";

import { api } from "../api";
import { lancerDeCarte } from "./lancer";
import type { Recit } from "./recits";

afterEach(() => vi.restoreAllMocks());

const r = (plus: Partial<Recit>) => ({ id: "x", etat: "reussie", ...plus }) as Recit;

function essai(...recits: Partial<Recit>[]) {
  const lancer = vi.spyOn(api.flux, "deCarte").mockResolvedValue({ execution: "x" });
  const lire = vi.spyOn(api.flux, "recit");
  for (const x of recits) lire.mockResolvedValueOnce(r(x));
  const finDuFlux = vi.fn(async () => {});
  const p = lancerDeCarte({ projectId: "p", finDuFlux }, "c", "Tri", { a: 1 });
  return { p, lancer, lire, finDuFlux };
}

describe("binome.flux.lancer", () => {
  it("rend le résultat, sans attendre si c'est déjà fini", async () => {
    const e = essai({ sortie: { n: 1 } });
    await expect(e.p).resolves.toEqual({ n: 1 });
    expect(e.lancer).toHaveBeenCalledWith("p", "c", "Tri", { a: 1 });
    expect(e.lire).toHaveBeenCalledWith("p", "x");
    expect(e.finDuFlux).not.toHaveBeenCalled();
    await expect(essai({}).p).resolves.toBeNull();
  });

  it("attend la fin", async () => {
    const e = essai({ etat: "en-cours" }, { sortie: "fait" });
    await expect(e.p).resolves.toBe("fait");
    expect(e.finDuFlux).toHaveBeenCalledWith("x");
    expect(e.lire).toHaveBeenLastCalledWith("p", "x");
  });

  it("un flux qui n'aboutit pas est une erreur", async () => {
    await expect(essai({ etat: "echouee", erreur: "raté" }).p).rejects.toThrow(/^raté$/);
    await expect(essai({ etat: "refusee", sortie: "trop long" }).p).rejects.toThrow(/^Refusé\. trop long$/);
    await expect(essai({ etat: "arretee" }).p).rejects.toThrow(/^Arrêté\.$/);
  });
});
