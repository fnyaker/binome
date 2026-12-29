// Un tunnel vu de la carte (docs/back-end.md § 4), avec une interface simulée.

import { beforeEach, describe, expect, it, vi } from "vitest";

import { LONGUEUR_MAX, creerTunnelsCarte } from "./tunnel-carte";

let dits: Record<string, unknown>[];
let transferts: unknown[];
let fautes: string[];
let tunnels: ReturnType<typeof creerTunnelsCarte>;

beforeEach(() => {
  [dits, transferts, fautes] = [[], [], []];
  tunnels = creerTunnelsCarte({
    dire: (m, t) => { dits.push(m); transferts.push(t); },
    proteger: (f) => { try { f(); } catch (e) { fautes.push((e as Error).message); } },
    signaler: (m) => fautes.push(m),
  });
});

const ouvert = (nom = "ecran") => {
  const t = tunnels.ouvrir(nom);
  const id = dits.at(-1)!.tunnel as number;
  tunnels.recevoir({ tunnel: id, ouvert: true });
  dits.length = transferts.length = 0;
  return { t, id };
};
const octets = (i: number) => [...new Uint8Array(dits[i].octets as ArrayBuffer)];

describe("un tunnel de la carte", () => {
  it("s'ouvre, reçoit, et dit ce qui est lu", () => {
    const vus: unknown[] = [];
    const t = tunnels.ouvrir("ecran");
    expect(t).toMatchObject({ nom: "ecran", surMessage: null, surOuverture: null, surFermeture: null });
    expect(dits).toEqual([{ tunnel: 1, ouvrir: "ecran" }]);
    // Sans fonction posée, rien ne casse.
    tunnels.recevoir({ tunnel: 1, ouvert: true });
    tunnels.recevoir({ tunnel: 1, octets: new ArrayBuffer(1) });
    tunnels.recevoir({ tunnel: 1, ouvert: false });
    t.surOuverture = () => vus.push("ouvert");
    t.surFermeture = () => vus.push("fermé");
    t.surMessage = (o) => vus.push(o);
    tunnels.recevoir({ tunnel: 1, ouvert: true });
    tunnels.recevoir({ tunnel: 1, octets: new Uint8Array([4, 5]).buffer });
    tunnels.recevoir({ tunnel: 1, octets: new ArrayBuffer(0) });
    tunnels.recevoir({ tunnel: 1, ouvert: false });
    expect(vus).toEqual(["ouvert", new Uint8Array([4, 5]), new Uint8Array(), "fermé"]);
    expect(dits.slice(1)).toEqual(Array(3).fill({ tunnel: 1, lu: true }));
    expect(fautes).toEqual([]);
  });

  it("dit lu un message que la carte n'a pas supporté", () => {
    const { t, id } = ouvert();
    // Un message d'une autre sorte ne ferme rien.
    tunnels.recevoir({ tunnel: id });
    void t.envoyer(new Uint8Array(1));
    expect(dits.splice(0)).toHaveLength(1);
    t.surMessage = () => { throw new Error("cassé"); };
    tunnels.recevoir({ tunnel: id, octets: new ArrayBuffer(1) });
    expect(fautes).toEqual(["cassé"]);
    expect(dits).toEqual([{ tunnel: id, lu: true }]);
  });

  it("envoie une copie, par transfert, et tient sa promesse au départ", async () => {
    const { t, id } = ouvert();
    const mien = new Uint8Array([1, 2, 3, 4]);
    const p = t.envoyer(mien.subarray(1, 3));
    const q = t.envoyer(mien.buffer);
    expect([octets(0), octets(1)]).toEqual([[2, 3], [1, 2, 3, 4]]);
    expect(transferts).toEqual([[dits[0].octets], [dits[1].octets]]);
    expect((dits[0].octets as ArrayBuffer).byteLength).toBe(2);
    expect(dits[1].octets).not.toBe(mien.buffer);
    const finis: string[] = [];
    void p.then(() => finis.push("p"));
    void q.then(() => finis.push("q"));
    tunnels.recevoir({ tunnel: id, parti: dits[1].n });
    await Promise.resolve();
    await Promise.resolve();
    expect(finis).toEqual(["q"]);
    tunnels.recevoir({ tunnel: id, parti: dits[0].n });
    tunnels.recevoir({ tunnel: id, parti: 99 });
    await expect(p).resolves.toBeUndefined();
    const r = t.envoyer(mien);
    tunnels.recevoir({ tunnel: id, perdu: dits[2].n, erreur: "Trop." });
    tunnels.recevoir({ tunnel: id, perdu: 99, erreur: "Trop." });
    await expect(r).rejects.toThrow("Trop.");
  });

  it("refuse d'envoyer trop gros, ou fermé", async () => {
    const t = tunnels.ouvrir("ecran");
    dits.length = 0;
    await expect(t.envoyer(new Uint8Array(1))).rejects.toThrow("Le tunnel « ecran » n'est pas ouvert.");
    tunnels.recevoir({ tunnel: 1, ouvert: true });
    await expect(t.envoyer(new Uint8Array(LONGUEUR_MAX + 1))).rejects.toThrow("Un message fait 16 Mio au plus.");
    expect(dits).toEqual([]);
    void t.envoyer(new Uint8Array(LONGUEUR_MAX));
    expect(dits).toHaveLength(1);
    tunnels.recevoir({ tunnel: 1, refus: "Pas déclaré." });
    tunnels.recevoir({ tunnel: 1, ouvert: false });
    expect(fautes).toEqual(["Pas déclaré."]);
    await expect(t.envoyer(new Uint8Array(1))).rejects.toThrow("Pas déclaré.");
  });

  it("une coupure rejette ce qui attendait, sans rejet non suivi", async () => {
    const { t, id } = ouvert();
    const rejets = vi.fn();
    process.on("unhandledRejection", rejets);
    const p = t.envoyer(new Uint8Array(1));
    void t.envoyer(new Uint8Array(1));
    tunnels.recevoir({ tunnel: id, ouvert: false });
    await expect(p).rejects.toThrow("Le tunnel « ecran » s'est fermé.");
    await new Promise((f) => setTimeout(f, 5));
    process.off("unhandledRejection", rejets);
    expect(rejets).not.toHaveBeenCalled();
    await expect(t.envoyer(new Uint8Array(1))).rejects.toThrow("n'est pas ouvert");
    tunnels.recevoir({ tunnel: id, ouvert: true });
    void t.envoyer(new Uint8Array(1));
    expect(dits).toHaveLength(3);
  });

  it("fermé par la carte, il ne dit plus rien", async () => {
    const { t, id } = ouvert();
    const autre = ouvert("son");
    expect(autre.id).not.toBe(id);
    t.surFermeture = t.surMessage = () => fautes.push("appelée");
    const p = t.envoyer(new Uint8Array(1));
    dits.length = 0;
    t.fermer();
    expect(dits).toEqual([{ tunnel: id, fermer: true }]);
    t.fermer();
    expect(dits).toHaveLength(1);
    await expect(p).rejects.toThrow("s'est fermé");
    await expect(t.envoyer(new Uint8Array(1))).rejects.toThrow("n'est pas ouvert");
    tunnels.recevoir({ tunnel: id, octets: new ArrayBuffer(1) });
    tunnels.recevoir({ tunnel: id, ouvert: false });
    expect(fautes).toEqual([]);
    expect(dits).toHaveLength(1);
    void autre.t.envoyer(new Uint8Array(1));
    expect(dits[1].tunnel).toBe(autre.id);
  });
});
