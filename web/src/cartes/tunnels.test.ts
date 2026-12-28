// Les tunnels côté interface (docs/back-end.md § 4) : une carte et un moteur
// simulés de chaque côté.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import * as carte from "./tunnel-carte";
import { ATTENTE_MAX, COUT, LONGUEUR_MAX, PLACE, REPRISE_MAX_MS, REPRISE_MS, TUNNELS_MAX, creerTunnels, urlTunnel } from "./tunnels";

class FaussePrise {
  binaryType: BinaryType = "blob";
  onmessage: ((e: MessageEvent) => void) | null = null;
  onclose: ((e: CloseEvent) => void) | null = null;
  envois: unknown[] = [];
  fermee = false;
  send(x: unknown) { this.envois.push(x); }
  close() { this.fermee = true; }
  dit(data: unknown) { this.onmessage?.({ data: data instanceof ArrayBuffer ? data : JSON.stringify(data) } as MessageEvent); }
  coupe() { this.onclose?.({} as CloseEvent); }
}

let prises: FaussePrise[];
let noms: string[];
let dits: Record<string, unknown>[];
let transferts: unknown[];
let tunnels: ReturnType<typeof creerTunnels>;

beforeEach(() => {
  vi.useFakeTimers();
  [prises, noms, dits, transferts] = [[], [], [], []];
  tunnels = creerTunnels({
    dire: (m, t) => { dits.push(m); transferts.push(t); },
    declares: () => ["ecran", "son"],
    relier: (nom) => {
      noms.push(nom);
      prises.push(new FaussePrise());
      return prises.at(-1)!;
    },
  });
});
afterEach(() => { vi.useRealTimers(); });

/** Un tunnel 1 relié, avec quelqu'un en face. */
const relie = (mode = "complet") => {
  tunnels.recevoir({ tunnel: 1, ouvrir: "ecran" });
  prises[0].dit({ mode });
  prises[0].dit({ ouvert: true });
  dits.length = 0;
  return prises[0];
};
const envoyer = (n: number, taille: number) => tunnels.recevoir({ tunnel: 1, n, octets: new ArrayBuffer(taille) });
const partis = () => dits.filter((d) => "parti" in d).map((d) => d.parti);

describe("un tunnel dans l'interface", () => {
  it("a son adresse, avec le jeton", () => {
    sessionStorage.setItem("binome.token", "j t");
    expect(urlTunnel("p", "c", "projet/a", { protocol: "http:", host: "h:1" })).toBe(
      "ws://h:1/api/projects/p/cartes/c/tunnels?nom=projet%2Fa&token=j+t",
    );
    expect(urlTunnel("p", "c", "a", { protocol: "https:", host: "h" })).toMatch(/^wss:\/\/h\//);
    expect(carte.LONGUEUR_MAX).toBe(LONGUEUR_MAX);
  });

  it("dit à la carte quand quelqu'un est en face, une fois", () => {
    tunnels.recevoir({ tunnel: 1, ouvrir: "ecran" });
    expect(noms).toEqual(["ecran"]);
    expect(prises[0].binaryType).toBe("arraybuffer");
    prises[0].dit({ mode: "complet" });
    envoyer(1, 1);
    expect([dits, prises[0].envois]).toEqual([[], []]);
    prises[0].dit({ ouvert: true });
    prises[0].dit({ ouvert: false });
    prises[0].dit({ ouvert: false });
    expect(dits).toEqual([{ tunnel: 1, ouvert: true }, { tunnel: 1, ouvert: false }]);
  });

  it("donne les octets par transfert, et accuse quand la carte a lu", () => {
    const p = relie();
    const octets = new ArrayBuffer(2);
    p.dit(octets);
    expect(dits).toEqual([{ tunnel: 1, octets }]);
    expect(transferts.at(-1)).toEqual([octets]);
    expect(p.envois).toEqual([]);
    tunnels.recevoir({ tunnel: 1, lu: true });
    expect(p.envois).toEqual(['{"lus":1}']);
    // Une carte qui en dit trop n'est pas crue.
    tunnels.recevoir({ tunnel: 1, lu: true });
    expect(p.envois).toHaveLength(1);
  });

  it("en complet, retient ce que l'autre bout n'a pas lu, dans l'ordre", () => {
    const p = relie();
    const quart = PLACE / 4 - COUT;
    for (let n = 1; n <= 6; n++) envoyer(n, quart);
    expect(partis()).toEqual([1, 2, 3, 4]);
    expect(p.envois).toHaveLength(4);
    p.dit({ lus: 1 });
    expect(partis()).toEqual([1, 2, 3, 4, 5]);
    // Un très gros message part seul.
    envoyer(7, PLACE);
    p.dit({ lus: 4 });
    expect(partis().at(-1)).toBe(6);
    envoyer(8, 0);
    p.dit({ lus: 1 });
    expect(partis().at(-1)).toBe(7);
    p.dit({ lus: 1 });
    expect(partis().at(-1)).toBe(8);
    expect(p.envois.map((o) => (o as ArrayBuffer).byteLength)).toEqual([...Array(6).fill(quart), PLACE, 0]);
  });

  it("refuse ce qui déborde, puis reprend", () => {
    const p = relie();
    const erreur = "Trop de messages en attente : attends la promesse de envoyer().";
    envoyer(1, LONGUEUR_MAX + 1);
    expect(dits).toEqual([{ tunnel: 1, perdu: 1, erreur }]);
    const fois = ATTENTE_MAX / LONGUEUR_MAX;
    for (let n = 2; n <= 2 + fois; n++) envoyer(n, LONGUEUR_MAX);
    expect(dits).toHaveLength(2);
    envoyer(90, 1);
    expect(dits.at(-1)).toEqual({ tunnel: 1, perdu: 90, erreur });
    p.dit({ lus: 1 });
    envoyer(91, 1);
    expect(dits.at(-1)).toEqual({ tunnel: 1, parti: 3 });
    // Une coupure rend toute la place.
    p.dit({ ouvert: false });
    p.dit({ ouvert: true });
    p.dit({ lus: 1 });
    dits.length = 0;
    for (let n = 100; n <= 100 + fois; n++) envoyer(n, LONGUEUR_MAX);
    expect(dits).toEqual([{ tunnel: 1, parti: 100 }]);
  });

  it("en direct, ne garde que le dernier message, et personne n'attend", () => {
    const p = relie("direct");
    for (let n = 1; n <= 5; n++) envoyer(n, n);
    expect(partis()).toEqual([1, 2, 3, 4]);
    p.dit({ lus: 1 });
    expect(partis()).toEqual([1, 2, 3, 4, 5]);
    expect(p.envois.map((o) => (o as ArrayBuffer).byteLength)).toEqual([1, 2, 5]);
    for (let n = 6; n < 30; n++) envoyer(n, LONGUEUR_MAX);
    expect(dits.some((d) => "perdu" in d)).toBe(false);
  });

  it("se relie après une coupure, de moins en moins vite", () => {
    const p = relie();
    p.dit(new ArrayBuffer(1));
    p.dit(new ArrayBuffer(1));
    envoyer(1, PLACE);
    envoyer(2, 1);
    dits.length = 0;
    p.coupe();
    expect(dits).toEqual([{ tunnel: 1, ouvert: false }]);
    let delai = REPRISE_MS;
    for (let i = 1; i < 8; i++) {
      vi.advanceTimersByTime(delai - 1);
      expect(prises).toHaveLength(i);
      vi.advanceTimersByTime(1);
      expect(prises).toHaveLength(i + 1);
      delai = Math.min(delai * 2, REPRISE_MAX_MS);
      if (i < 7) prises[i].coupe();
    }
    expect(dits).toHaveLength(1);
    const q = prises.at(-1)!;
    // La carte finit de lire l'ancienne prise : la nouvelle n'en sait rien.
    q.dit({ mode: "complet" });
    q.dit({ ouvert: true });
    q.dit(new ArrayBuffer(1));
    for (let i = 0; i < 2; i++) tunnels.recevoir({ tunnel: 1, lu: true });
    expect(q.envois).toEqual([]);
    tunnels.recevoir({ tunnel: 1, lu: true });
    expect(q.envois).toEqual(['{"lus":1}']);
    // Rien n'est rejoué, et la place est entière.
    envoyer(3, 1);
    expect(partis()).toEqual([3]);
    // Relié, il repart du délai court.
    q.coupe();
    vi.advanceTimersByTime(REPRISE_MS);
    expect(prises).toHaveLength(9);
  });

  it("se ferme avec la carte, et ne revient pas", () => {
    const p = relie();
    tunnels.recevoir({ tunnel: 1, fermer: true });
    expect(p.fermee).toBe(true);
    expect([p.onmessage, p.onclose]).toEqual([null, null]);
    envoyer(1, 1);
    tunnels.recevoir({ tunnel: 1, lu: true });
    expect(p.envois).toEqual([]);
    tunnels.recevoir({ tunnel: 2, ouvrir: "son" });
    prises[1].coupe();
    tunnels.fermer();
    vi.advanceTimersByTime(60_000);
    expect(prises).toHaveLength(2);
    tunnels.recevoir({ tunnel: 2, fermer: true });
    expect(dits).toEqual([]);
  });

  it("n'en ouvre que de déclarés, et pas sans fin", () => {
    tunnels.recevoir({ tunnel: 7, ouvrir: "autre" });
    expect(dits).toEqual([{ tunnel: 7, refus: "La carte n'a pas de tunnel « autre » : ajoute-le à manifeste.tunnels." }]);
    for (let i = 1; i <= TUNNELS_MAX; i++) tunnels.recevoir({ tunnel: i, ouvrir: "son" });
    tunnels.recevoir({ tunnel: 1, ouvrir: "son" });
    expect(prises).toHaveLength(TUNNELS_MAX);
    tunnels.recevoir({ tunnel: 99, ouvrir: "son" });
    expect(dits.at(-1)).toEqual({ tunnel: 99, refus: "Trop de tunnels ouverts : 20 au plus par carte." });
    tunnels.fermer();
    tunnels.recevoir({ tunnel: 1, ouvrir: "son" });
    tunnels.recevoir({ tunnel: 1, ouvrir: "son" });
    expect(prises).toHaveLength(TUNNELS_MAX + 1);
  });

  it("ignore un message de travers", () => {
    const p = relie();
    for (const m of [{ n: 1 }, { n: 1, octets: "texte" }, { octets: new ArrayBuffer(1) }, {}]) tunnels.recevoir({ tunnel: 1, ...m });
    tunnels.recevoir({ tunnel: 5, n: 1, octets: new ArrayBuffer(1) });
    expect([dits, p.envois, p.fermee]).toEqual([[], [], false]);
  });
});
