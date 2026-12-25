// Le canal d'une carte (docs/echanges.md), avec un bus simulé.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type Canal, ECART_MS, REPRISE_MS, creerCanal } from "./canal";
import type { Evenement } from "./pont-carte";

let emis: unknown[][];
let reponses: { ok: () => void; ko: (e: Error) => void }[];
let abonne: ((d: unknown, e: Evenement) => void) | undefined;
let refus: Error | undefined;
let ecoutes: string[];
let fins: number;
let gardes: unknown[][];
let canal: Canal;
let heure: number;

const lien = {
  carte: "c1",
  emettre: (...a: unknown[]) => {
    emis.push(a);
    return new Promise<void>((ok, ko) => reponses.push({ ok, ko }));
  },
  garder: (...a: unknown[]) => void gardes.push(a),
  ecouter: (sujet: string, f: (d: unknown, e: Evenement) => void) => {
    ecoutes.push(sujet);
    if (refus) return Promise.reject(refus);
    abonne = f;
    return Promise.resolve(() => void (fins += 1));
  },
  proteger: (f: () => void) => f(),
};
const evt = (donnees: unknown, de = "carte:c2"): Evenement => {
  heure += 1;
  return { sujet: "s", donnees, de: { id: de, nom: "x" }, portee: "projet", horodatage: heure };
};
/** Un événement arrive du moteur. */
const arrive = (donnees: unknown, de?: string) => abonne!(donnees, evt(donnees, de));
const calme = (ms: number) => vi.advanceTimersByTimeAsync(ms);

beforeEach(() => {
  vi.useFakeTimers();
  emis = [];
  gardes = [];
  reponses = [];
  ecoutes = [];
  fins = 0;
  heure = 0;
  abonne = undefined;
  refus = undefined;
  canal = creerCanal(lien, "s", "projet");
});
afterEach(() => vi.useRealTimers());

describe("écrire", () => {
  it("part aussitôt, puis au plus un envoi à la fois, espacés, la dernière valeur seulement", async () => {
    canal.ecrire(1);
    expect(emis).toEqual([["s", 1, "projet"]]);
    canal.ecrire(2);
    canal.ecrire(3);
    await calme(1000);
    // Le premier envoi n'a pas répondu : rien d'autre ne part.
    expect(emis).toHaveLength(1);
    reponses[0].ok();
    await calme(ECART_MS - 1);
    expect(emis).toHaveLength(1);
    await calme(1);
    expect(emis).toEqual([["s", 1, "projet"], ["s", 3, "projet"]]);
    reponses[1].ok();
    await calme(1000);
    expect(emis).toHaveLength(2);
    canal.ecrire(4);
    expect(emis).toHaveLength(3);
  });

  it("garde une copie : changer l'objet ensuite ne change rien", async () => {
    const v = { a: 1 };
    canal.ecrire(v);
    v.a = 2;
    expect(canal.lire()).toEqual({ a: 1 });
    (canal.lire() as { a: number }).a = 3;
    expect(canal.lire()).toEqual({ a: 1 });
    expect(emis[0][1]).toEqual({ a: 1 });
    canal.ecrire(undefined);
    expect(canal.lire()).toBeNull();
  });

  it("au-delà du débit réglé, la dernière valeur repart une seconde après", async () => {
    canal.ecrire(1);
    reponses[0].ko(new Error("Trop d'événements : 5 par seconde au plus."));
    await calme(REPRISE_MS - 1);
    expect(emis).toHaveLength(1);
    await calme(1);
    expect(emis[1]).toEqual(["s", 1, "projet"]);
    canal.ecrire(2);
    reponses[1].ko(new Error("Trop d'événements : 5 par seconde au plus."));
    await calme(REPRISE_MS);
    expect(emis[2]).toEqual(["s", 2, "projet"]);
  });

  it("confie à l'interface ce qui attend, au cas où la carte se ferme", async () => {
    canal.ecrire(1);
    expect(gardes).toEqual([]);
    canal.ecrire(2);
    canal.ecrire(3);
    expect(gardes).toEqual([["s", 2, "projet"], ["s", 3, "projet"]]);
    reponses[0].ok();
    await calme(ECART_MS);
    reponses[1].ko(new Error("Trop d'événements : 5 par seconde au plus."));
    await calme(0);
    expect(gardes).toHaveLength(3);
    expect(gardes[2]).toEqual(["s", 3, "projet"]);
    await calme(REPRISE_MS);
    expect(emis).toHaveLength(3);
    expect(gardes).toHaveLength(3);
  });

  it("un autre refus n'est pas répété, et n'arrête pas les écritures suivantes", async () => {
    canal.ecrire(1);
    reponses[0].ko(new Error("Donnée refusée"));
    await calme(REPRISE_MS * 2);
    expect(emis).toHaveLength(1);
    canal.ecrire(2);
    expect(emis).toHaveLength(2);
  });
});

describe("suivre", () => {
  it("s'abonne au premier abonné seulement, et donne la valeur du moment à chacun", async () => {
    const [a, b] = [vi.fn(), vi.fn()];
    expect(canal.lire()).toBeUndefined();
    expect(ecoutes).toEqual([]);
    canal.surChangement(a);
    expect(a).not.toHaveBeenCalled();
    arrive({ v: 1 });
    expect(a.mock.calls).toEqual([[{ v: 1 }, expect.objectContaining({ horodatage: 1 })]]);
    canal.surChangement(b);
    expect(b.mock.calls).toEqual([[{ v: 1 }, expect.objectContaining({ horodatage: 1 })]]);
    expect(ecoutes).toEqual(["s"]);
    expect(canal.lire()).toEqual({ v: 1 });
    // Une valeur écrite ici n'a pas d'événement.
    canal.ecrire(5);
    const c = vi.fn();
    canal.surChangement(c);
    expect(c.mock.calls).toEqual([[5, undefined]]);
    expect(a).toHaveBeenCalledTimes(1);
  });

  it("chaque abonné reçoit sa copie, et la même valeur ne revient pas deux fois", () => {
    const vus: { v: number }[] = [];
    canal.surChangement((d) => ((d as { v: number }).v += 10));
    canal.surChangement((d) => vus.push(d as { v: number }));
    arrive({ v: 1 });
    arrive({ v: 1 });
    expect(vus).toEqual([{ v: 1 }]);
    expect(canal.lire()).toEqual({ v: 1 });
  });

  it("sa propre écriture ne revient pas, même clés rangées autrement", async () => {
    const f = vi.fn();
    canal.surChangement(f);
    canal.ecrire({ b: 1, a: [{ d: 1, c: null }] });
    arrive({ a: [{ c: null, d: 1 }], b: 1 }, "carte:c1");
    expect(f).not.toHaveBeenCalled();
    // Les listes gardent leur ordre : [1, 2] n'est pas [2, 1].
    arrive([1, 2]);
    arrive([2, 1]);
    expect(f).toHaveBeenCalledTimes(2);
  });

  it("une écriture ancienne qui revient ne remplace pas la plus récente", async () => {
    const f = vi.fn();
    canal.surChangement(f);
    canal.ecrire(1);
    reponses[0].ok();
    canal.ecrire(2);
    await calme(ECART_MS);
    expect(emis).toHaveLength(2);
    arrive(1, "carte:c1");
    arrive(2, "carte:c1");
    expect(f).not.toHaveBeenCalled();
    expect(canal.lire()).toBe(2);
  });

  it("une autre carte qui écrit comme moi avant ne passe pas pour mon écriture", async () => {
    const f = vi.fn();
    canal.surChangement(f);
    canal.ecrire(1);
    reponses[0].ok();
    canal.ecrire(2);
    await calme(ECART_MS);
    arrive(1);
    expect(f).toHaveBeenCalledWith(1, expect.anything());
  });

  it("un refus n'oublie que l'écriture refusée", async () => {
    const f = vi.fn();
    canal.surChangement(f);
    for (const [i, v] of [1, 2, 3].entries()) {
      canal.ecrire(v);
      if (v === 3) reponses[i].ko(new Error("Donnée refusée"));
      else reponses[i].ok();
      await calme(ECART_MS);
    }
    // 2 est parti après et reviendra : 1 est dépassé.
    arrive(1, "carte:c1");
    expect(f).not.toHaveBeenCalled();
  });

  it("la même carte ouverte dans un autre onglet se suit", () => {
    const f = vi.fn();
    canal.surChangement(f);
    arrive(7, "carte:c1");
    expect(f).toHaveBeenCalledWith(7, expect.anything());
  });

  it("la valeur d'une autre carte cède à celle qui va partir d'ici", async () => {
    const f = vi.fn();
    canal.surChangement(f);
    canal.ecrire(1);
    canal.ecrire(2);
    arrive(9);
    expect(f).not.toHaveBeenCalled();
    expect(canal.lire()).toBe(2);
  });

  it("deux cartes écrivent en même temps : chacune finit sur la dernière du moteur", () => {
    const f = vi.fn();
    canal.surChangement(f);
    canal.ecrire(1);
    // L'autre est passée juste avant la mienne : la mienne l'emporte.
    arrive(9);
    arrive(1, "carte:c1");
    expect(f.mock.calls.map((c) => c[0])).toEqual([9, 1]);
    expect(canal.lire()).toBe(1);
    // L'autre est passée après.
    arrive(8);
    expect(canal.lire()).toBe(8);
  });

  it("une écriture refusée ne se confond pas avec celle d'un autre onglet", async () => {
    const f = vi.fn();
    canal.surChangement(f);
    canal.ecrire(1);
    reponses[0].ko(new Error("Donnée refusée"));
    await calme(ECART_MS);
    canal.ecrire(2);
    reponses[1].ok();
    await calme(ECART_MS);
    // Si 1 comptait encore comme partie, ce 1 d'un autre onglet serait ignoré.
    arrive(1, "carte:c1");
    expect(f).toHaveBeenCalledWith(1, expect.anything());
  });

  it("écrire sans écouter n'attend aucun retour", async () => {
    canal.ecrire(1);
    reponses[0].ok();
    await calme(ECART_MS);
    canal.ecrire(2);
    const f = vi.fn();
    canal.surChangement(f);
    // La dernière valeur gardée par le moteur, écrite ici avant l'abonnement.
    arrive(1, "carte:c1");
    expect(f.mock.calls.map((c) => c[0])).toEqual([2, 1]);
  });
});

describe("cesser", () => {
  it("le dernier abonné parti, l'abonnement s'arrête, et peut reprendre", async () => {
    const f = vi.fn();
    const g = vi.fn();
    const finF = canal.surChangement(f);
    const finG = canal.surChangement(f);
    finF();
    await calme(0);
    expect(fins).toBe(0);
    arrive(1);
    expect(f).toHaveBeenCalledTimes(1);
    finG();
    await calme(0);
    expect(fins).toBe(1);
    canal.surChangement(g);
    expect(ecoutes).toEqual(["s", "s"]);
  });

  it("fermer retire tout le monde ; fermer deux fois ne fait rien", async () => {
    const f = vi.fn();
    canal.surChangement(f);
    canal.ecrire(1);
    canal.fermer();
    canal.fermer();
    await calme(0);
    expect(fins).toBe(1);
    arrive(4);
    expect(f).not.toHaveBeenCalled();
    // Ce qui était parti avant ne compte plus.
    canal.surChangement(f);
    f.mockClear();
    arrive(1, "carte:c1");
    expect(f).toHaveBeenCalledWith(1, expect.anything());
  });

  it("un abonnement refusé peut être retenté, sans rejet perdu", async () => {
    refus = new Error("La carte n'écoute pas « s »");
    const fin = canal.surChangement(vi.fn());
    fin();
    canal.surChangement(vi.fn());
    await calme(0);
    refus = undefined;
    const f = vi.fn();
    canal.surChangement(f);
    expect(ecoutes).toHaveLength(3);
    arrive(3);
    expect(f).toHaveBeenCalledTimes(1);
  });

  it("le refus tardif d'un ancien abonnement ne touche pas le nouveau", async () => {
    refus = new Error("La carte n'écoute pas « s »");
    const fin = canal.surChangement(vi.fn());
    fin();
    refus = undefined;
    canal.surChangement(vi.fn());
    await calme(0);
    canal.surChangement(vi.fn());
    expect(ecoutes).toHaveLength(2);
  });
});
