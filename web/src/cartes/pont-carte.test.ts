// Le pont côté carte (docs/cartes.md § 4), avec un parent simulé : les
// messages reçus passent par `recevoir`, ceux envoyés par `postMessage`.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { moduleLivre } from "../../essais/depot";
import { SUITE_MS } from "../defiler";
import { PROPRIETES } from "../theme/accent";
import { type Fenetre, type Init, PROPRIETES_ACCENT, installerPont, situer } from "./pont-carte";

const init = (): Init => ({
  carte: "c1",
  titre: "Compteur",
  etat: { n: 1, liste: [1, 2] },
  theme: "encre",
  lignes: { html: 10, js: 20 },
});

let envoyes: unknown[];
let parent: { postMessage: (m: unknown, cible: string) => void };
let pont: ReturnType<typeof installerPont>;

beforeEach(() => {
  vi.useFakeTimers();
  envoyes = [];
  parent = { postMessage: vi.fn((m: unknown, cible: string) => { expect(cible).toBe("*"); envoyes.push(m); }) };
  document.documentElement.setAttribute("data-theme", "encre");
  document.documentElement.removeAttribute("style");
  pont = installerPont(init(), { fenetre: window, parent });
});

afterEach(() => {
  pont.arreter();
  vi.useRealTimers();
});

const depuisParent = (data: unknown) => pont.recevoir({ data, source: parent });
const appels = () => envoyes.filter((m) => (m as { op?: string }).op);
const signaux = (s: string) => envoyes.filter((m) => (m as { signal?: string }).signal === s);

describe("l'isolement", () => {
  it("retire un cadre imbriqué, le signale, et s'arrête avec le pont", async () => {
    document.body.append(document.createElement("iframe"));
    await Promise.resolve();
    expect(document.querySelector("iframe")).toBeNull();
    expect(signaux("erreur")).toEqual([
      {
        binome: 1,
        signal: "erreur",
        erreur: {
          message: "Cadre imbriqué retiré (<iframe>) : une carte ne peut pas contenir d'autre page.",
          champ: "html",
        },
      },
    ]);
    pont.arreter();
    const cadre = document.createElement("iframe");
    document.body.append(cadre);
    await Promise.resolve();
    expect(cadre.isConnected).toBe(true);
    cadre.remove();
  });
});

describe("l'objet binome", () => {
  it("se présente et dit qu'il est prêt", () => {
    expect(pont.binome.carte).toEqual({ id: "c1", titre: "Compteur" });
    expect(envoyes[0]).toEqual({ binome: 1, signal: "pret" });
  });

  it("lit l'état tout de suite, en copie", () => {
    expect(pont.binome.etat.lire()).toEqual({ n: 1, liste: [1, 2] });
    expect(pont.binome.etat.lire("n")).toBe(1);
    expect(pont.binome.etat.lire("absente")).toBeUndefined();
    (pont.binome.etat.lire("liste") as number[]).push(3);
    (pont.binome.etat.lire() as Record<string, unknown>).n = 9;
    expect(pont.binome.etat.lire()).toEqual({ n: 1, liste: [1, 2] });
  });

  it("écrit l'état par l'interface, et le voit tout de suite", async () => {
    const p = pont.binome.etat.ecrire("n", 2);
    expect(appels()).toEqual([{ binome: 1, n: 1, op: "etat.ecrire", args: { cle: "n", valeur: 2 } }]);
    expect(pont.binome.etat.lire("n")).toBe(2);
    depuisParent({ binome: 1, n: 1, ok: true, valeur: null });
    await expect(p).resolves.toBeNull();
    // null ou undefined retire la clé.
    void pont.binome.etat.ecrire("n", undefined);
    expect(appels()[1]).toEqual({ binome: 1, n: 2, op: "etat.ecrire", args: { cle: "n", valeur: null } });
    expect(pont.binome.etat.lire()).toEqual({ liste: [1, 2] });
    void pont.binome.etat.ecrire("liste", null);
    expect(pont.binome.etat.lire()).toEqual({});
  });

  it("suit les changements de l'état, d'où qu'ils viennent", () => {
    const vus: unknown[] = [];
    const fin = pont.binome.etat.surChangement((e) => vus.push(e));
    depuisParent({ binome: 1, evenement: "etat", etat: { n: 5 } });
    expect(vus).toEqual([{ n: 5 }]);
    expect(pont.binome.etat.lire()).toEqual({ n: 5 });
    (vus[0] as Record<string, number>).n = 7;
    expect(pont.binome.etat.lire("n")).toBe(5);
    fin();
    depuisParent({ binome: 1, evenement: "etat", etat: { n: 6 } });
    expect(vus).toHaveLength(1);
    expect(pont.binome.etat.lire("n")).toBe(6);
  });

  it("une erreur d'un abonné est remontée sans arrêter les autres", () => {
    const vus: number[] = [];
    pont.binome.etat.surChangement(() => { throw new Error("abonné cassé"); });
    pont.binome.etat.surChangement(() => vus.push(1));
    depuisParent({ binome: 1, evenement: "etat", etat: {} });
    expect(vus).toEqual([1]);
    expect(signaux("erreur")).toEqual([
      { binome: 1, signal: "erreur", erreur: expect.objectContaining({ message: "Error: abonné cassé", champ: "js" }) },
    ]);
  });

  it("lit et modifie le canevas, demande, change de taille", async () => {
    const lu = pont.binome.canevas.lire("n1");
    void pont.binome.canevas.modifier("n1", { texte: "x" });
    void pont.binome.demander("Combien ?", "Critique");
    void pont.binome.demander("Et toi ?");
    void pont.binome.taille(400, 300);
    expect(appels()).toStrictEqual([
      { binome: 1, n: 1, op: "canevas.lire", args: { id: "n1" } },
      { binome: 1, n: 2, op: "canevas.modifier", args: { id: "n1", champs: { texte: "x" } } },
      { binome: 1, n: 3, op: "demander", args: { question: "Combien ?", agent: "Critique" } },
      { binome: 1, n: 4, op: "demander", args: { question: "Et toi ?" } },
      { binome: 1, n: 5, op: "taille", args: { largeur: 400, hauteur: 300 } },
    ]);
    depuisParent({ binome: 1, n: 1, ok: true, valeur: { id: "n1", texte: "t" } });
    await expect(lu).resolves.toEqual({ id: "n1", texte: "t" });
  });

  it("une réponse refusée rejette avec le message de l'interface", async () => {
    const p = pont.binome.canevas.lire("x");
    depuisParent({ binome: 1, n: 1, ok: false, erreur: "La carte n'a pas le droit de lire « x »." });
    await expect(p).rejects.toThrow("La carte n'a pas le droit de lire « x ».");
    // Une réponse sans demande, ou déjà reçue, ne fait rien.
    depuisParent({ binome: 1, n: 1, ok: true, valeur: 1 });
    depuisParent({ binome: 1, n: 99, ok: true, valeur: 1 });
    depuisParent({ binome: 1, n: 99, ok: false, erreur: "x" });
  });

  it("écoute les vrais messages de la fenêtre, jusqu'à l'arrêt", () => {
    pont.arreter();
    // Ici le parent est la fenêtre elle-même : jsdom n'accepte qu'une fenêtre pour source.
    pont = installerPont(init(), { fenetre: window, parent: window as unknown as typeof parent });
    const message = (etat: unknown) =>
      window.dispatchEvent(new MessageEvent("message", { data: { binome: 1, evenement: "etat", etat }, source: window }));
    message({ vu: 1 });
    expect(pont.binome.etat.lire()).toEqual({ vu: 1 });
    pont.arreter();
    message({ vu: 2 });
    expect(pont.binome.etat.lire()).toEqual({ vu: 1 });
  });

  it("retient l'envoi d'un formulaire, que la carte reçoit quand même", () => {
    const form = document.createElement("form");
    document.body.append(form);
    const recu = vi.fn();
    form.addEventListener("submit", recu);
    const envoi = () => form.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    expect(envoi()).toBe(false);
    expect(recu).toHaveBeenCalledOnce();
    pont.arreter();
    expect(envoi()).toBe(true);
    form.remove();
  });

  it("donne les paramètres du modèle, en copie", () => {
    expect(pont.binome.parametres.lire()).toEqual({});
    expect(pont.binome.parametres.lire("x")).toBeUndefined();
    pont.arreter();
    pont = installerPont({ ...init(), parametres: { x: [1] } }, { fenetre: window, parent });
    (pont.binome.parametres.lire("x") as number[]).push(2);
    expect(pont.binome.parametres.lire()).toEqual({ x: [1] });
  });

  it("n'écoute que son parent et ses propres messages", async () => {
    const p = pont.binome.canevas.lire("n1");
    pont.recevoir({ data: { binome: 1, n: 1, ok: true, valeur: "faux" }, source: window });
    pont.recevoir({ data: { binome: 1, evenement: "etat", etat: { pirate: 1 } }, source: {} });
    depuisParent({ n: 1, ok: true, valeur: "sans marque" });
    depuisParent({ binome: 2, n: 1, ok: true, valeur: "autre version" });
    depuisParent(null);
    depuisParent("texte");
    expect(pont.binome.etat.lire()).toEqual({ n: 1, liste: [1, 2] });
    depuisParent({ binome: 1, n: 1, ok: true, valeur: "vrai" });
    await expect(p).resolves.toBe("vrai");
  });

  it("garde une note dans la mémoire du projet", async () => {
    const p = pont.binome.memoire.retenir({ titre: "T", texte: "x" });
    expect(appels()).toEqual([{ binome: 1, n: 1, op: "memoire.retenir", args: { titre: "T", texte: "x" } }]);
    depuisParent({ binome: 1, n: 1, ok: true, valeur: { id: "n1" } });
    await expect(p).resolves.toEqual({ id: "n1" });
  });

  it("lance un flux, avec une entrée ou sans, et rend son résultat", async () => {
    const p = pont.binome.flux.lancer("Trier", { x: 1 });
    pont.binome.flux.lancer("Trier").catch(() => {});
    expect(appels()).toEqual([
      { binome: 1, n: 1, op: "flux.lancer", args: { nom: "Trier", entree: { x: 1 } } },
      { binome: 1, n: 2, op: "flux.lancer", args: { nom: "Trier", entree: {} } },
    ]);
    depuisParent({ binome: 1, n: 1, ok: true, valeur: "trié" });
    await expect(p).resolves.toBe("trié");
  });
});

const evt = (sujet: string, horodatage: number, donnees: unknown) => ({ sujet, horodatage, donnees, de: { id: "a1", nom: "A" } });
const bus = (e: unknown) => depuisParent({ binome: 1, evenement: "bus", bus: e });

describe("les fichiers du plugin", () => {
  const page = (plugin?: Init["plugin"]) => {
    pont.arreter();
    pont = installerPont({ ...init(), ...(plugin === undefined ? {} : { plugin }) }, { fenetre: window, parent });
    return pont.binome.plugin;
  };
  const base = "/p/abc/0123/";

  it("sans plugin, il vaut null", () => {
    expect(page()).toBeNull();
    expect(page(null)).toBeNull();
  });

  it("donne une adresse entière, sur l'origine de la page", () => {
    const p = page({ nom: "meteo", base })!;
    expect(p.nom).toBe("meteo");
    expect(p.adresse("app.js")).toBe(`${window.location.origin}/p/abc/0123/app.js`);
    expect(p.adresse("a b/é?#.wasm")).toBe(`${window.location.origin}/p/abc/0123/a%20b/%C3%A9%3F%23.wasm`);
    expect(p.adresse("%2e%2e/x")).toBe(`${window.location.origin}/p/abc/0123/%252e%252e/x`);
    expect(p.adresse("a..b.js")).toBe(`${window.location.origin}/p/abc/0123/a..b.js`);
  });

  it("refuse un chemin vide, absolu, ou qui remonte", () => {
    const p = page({ nom: "meteo", base })!;
    for (const chemin of ["", "/app.js", "../app.js", "a/../../b", "a//b", "a/", "./app.js", "https://ailleurs.fr/x", undefined as unknown as string])
      expect(() => p.adresse(chemin), String(chemin)).toThrow("n'est pas un chemin de « fichiers/ »");
  });
});

describe("le module Rust", () => {
  const page = (rust?: Init["rust"]) => {
    pont.arreter();
    pont = installerPont({ ...init(), ...(rust ? { rust } : {}) }, { fenetre: window, parent });
    return pont.binome;
  };
  it("dit pourquoi il manque", async () => {
    await expect(page({ raison: "Pas de conteneur." }).rust()).rejects.toThrow("Pas de conteneur.");
    await expect(page().rust()).rejects.toThrow(/Rust/);
  });
  it("lit l'état de la carte et rend ses fonctions", async () => {
    const module = moduleLivre("rust").toString("base64");
    const m = await page({ module }).rust();
    expect(m.premiers({ limite: 10 })).toEqual({ combien: 4, dernier: 7 });
  });
  it("écrit son journal dans la console, et lit l'état de la carte", async () => {
    const memory = new WebAssembly.Memory({ initial: 1 });
    let longueur = 0;
    let demander = (..._: number[]) => 0;
    const ecrire = (t: string, ou = 8) => {
      const o = new TextEncoder().encode(t);
      new Uint8Array(memory.buffer).set(o, ou);
      return (longueur = o.length);
    };
    const exports = {
      memory,
      binome_place: (n: number) => ((longueur = n), 8),
      binome_adresse: () => 8,
      binome_longueur: () => longueur,
      binome_noms: () => void ecrire('["agir"]'),
      binome_appeler: () => {
        demander(0, 500, ecrire("bonjour", 500), 0, 0);
        // La réponse à « n » est déjà à sa place : la fonction la rend.
        demander(2, 500, ecrire("n", 500), 0, 0);
        return 0;
      },
    };
    const lancer = vi.spyOn(WebAssembly, "instantiate").mockImplementation((async (_: unknown, i: { binome: { demander: typeof demander } }) => {
      demander = i.binome.demander;
      return { instance: { exports } };
    }) as never);
    const journal = vi.spyOn(console, "log").mockImplementation(() => {});
    expect((await page({ module: btoa("x") }).rust()).agir()).toBe(1);
    expect(journal).toHaveBeenCalledExactlyOnceWith("bonjour");
    lancer.mockRestore();
    journal.mockRestore();
  });
});

describe("le bus d'événements", () => {
  it("émet par l'interface et rend l'événement", async () => {
    const p = pont.binome.emettre("x", { v: 1 }, "projet");
    expect(appels()).toEqual([{ binome: 1, n: 1, op: "bus.emettre", args: { sujet: "x", donnees: { v: 1 }, portee: "projet" } }]);
    depuisParent({ binome: 1, n: 1, ok: true, valeur: { horodatage: 3 } });
    await expect(p).resolves.toEqual({ horodatage: 3 });
    void pont.binome.emettre("y");
    expect(appels()[1]).toEqual({ binome: 1, n: 2, op: "bus.emettre", args: { sujet: "y", donnees: null, portee: undefined } });
  });

  it("un refus non attrapé ne compte pas deux fois : le moteur l'a déjà rangé", async () => {
    const rejets = vi.fn();
    window.addEventListener("unhandledrejection", rejets);
    const p = pont.binome.emettre("x", 1);
    depuisParent({ binome: 1, n: 1, ok: false, erreur: "Donnée refusée" });
    await expect(p).rejects.toThrow("Donnée refusée");
    void pont.binome.emettre("x", 2);
    depuisParent({ binome: 1, n: 2, ok: false, erreur: "Donnée refusée" });
    void pont.binome.ecouter("x", () => {});
    depuisParent({ binome: 1, n: 3, ok: false, erreur: "La carte n'écoute pas « x »" });
    await vi.advanceTimersByTimeAsync(10);
    window.removeEventListener("unhandledrejection", rejets);
    expect(rejets).not.toHaveBeenCalled();
    expect(signaux("erreur")).toEqual([]);
  });

  it("s'abonne : la dernière valeur, puis les suivantes, jamais en arrière", async () => {
    const vus: unknown[] = [];
    const p = pont.binome.ecouter("x", (d, e) => vus.push([d, e.horodatage]));
    expect(appels()).toEqual([{ binome: 1, n: 1, op: "bus.ecouter", args: { sujet: "x" } }]);
    // Un événement en direct arrive avant la réponse : la dernière valeur, plus ancienne, est ignorée.
    bus(evt("x", 5, "b"));
    depuisParent({ binome: 1, n: 1, ok: true, valeur: evt("x", 4, "a") });
    const fin = await p;
    expect(vus).toEqual([["b", 5]]);
    bus(evt("x", 5, "b"));
    bus(evt("y", 6, "autre sujet"));
    bus(evt("x", 7, { c: 1 }));
    expect(vus).toEqual([["b", 5], [{ c: 1 }, 7]]);
    // La carte reçoit une copie.
    (vus[1] as [Record<string, number>])[0].c = 9;
    // Des messages mal formés, ou d'une autre sorte, sont ignorés.
    bus(null);
    bus({ sujet: 3 });
    depuisParent({ binome: 1, evenement: "autre", bus: evt("x", 9, "ailleurs") });
    expect(vus).toHaveLength(2);
    fin();
    bus(evt("x", 10, "après"));
    expect(vus).toHaveLength(2);
  });

  it("chaque abonné reçoit la dernière valeur, même déjà vue par un autre", async () => {
    const a: unknown[] = [];
    const b: unknown[] = [];
    const pa = pont.binome.ecouter("x", (d) => a.push(d));
    depuisParent({ binome: 1, n: 1, ok: true, valeur: evt("x", 3, "v") });
    await pa;
    const pb = pont.binome.ecouter("x", (d) => b.push(d));
    depuisParent({ binome: 1, n: 2, ok: true, valeur: evt("x", 3, "v") });
    await pb;
    expect([a, b]).toEqual([["v"], ["v"]]);
    // Sans dernière valeur, rien n'arrive.
    const c = vi.fn();
    const pc = pont.binome.ecouter("z", c);
    depuisParent({ binome: 1, n: 3, ok: true, valeur: null });
    await pc;
    expect(c).not.toHaveBeenCalled();
  });

  it("un abonné qui plante est signalé, les autres reçoivent quand même", async () => {
    const bon = vi.fn();
    void pont.binome.ecouter("x", () => {
      throw new Error("boum");
    });
    void pont.binome.ecouter("x", bon);
    bus(evt("x", 1, "v"));
    expect(bon).toHaveBeenCalledWith("v", evt("x", 1, "v"));
    expect(signaux("erreur")).toEqual([{ binome: 1, signal: "erreur", erreur: expect.objectContaining({ message: "Error: boum", champ: "js" }) }]);
  });

  it("un abonnement refusé ne reçoit rien", async () => {
    const f = vi.fn();
    const p = pont.binome.ecouter("x", f);
    depuisParent({ binome: 1, n: 1, ok: false, erreur: "La carte n'écoute pas « x »" });
    await expect(p).rejects.toThrow("La carte n'écoute pas « x »");
    bus(evt("x", 1, "v"));
    expect(f).not.toHaveBeenCalled();
  });
});

const repondre = (n: number, valeur: unknown) => depuisParent({ binome: 1, n, ok: true, valeur });
const refuser = (n: number, erreur: string) => depuisParent({ binome: 1, n, ok: false, erreur });
const attendre = () => vi.advanceTimersByTimeAsync(0);

describe("les échanges standard", () => {
  it("un canal écrit et suit par le bus, sans revoir sa propre écriture", async () => {
    const c = pont.binome.canal("x", "projet");
    const f = vi.fn();
    c.surChangement(f);
    c.ecrire({ valeur: 1 });
    expect(appels()).toEqual([
      { binome: 1, n: 1, op: "bus.ecouter", args: { sujet: "x" } },
      { binome: 1, n: 2, op: "bus.emettre", args: { sujet: "x", donnees: { valeur: 1 }, portee: "projet" } },
    ]);
    bus({ ...evt("x", 1, { valeur: 1 }), de: { id: "carte:c1", nom: "Compteur" } });
    expect(f).not.toHaveBeenCalled();
    bus(evt("x", 2, { valeur: 2 }));
    expect(f).toHaveBeenCalledWith({ valeur: 2 }, evt("x", 2, { valeur: 2 }));
    // Ce qui attend son tour est confié à l'interface.
    c.ecrire(3);
    expect(signaux("garder")).toEqual([{ binome: 1, signal: "garder", sujet: "x", donnees: 3, portee: "projet" }]);
  });

  it("un abonné du canal qui plante est signalé, les autres reçoivent quand même", () => {
    const c = pont.binome.canal("x");
    c.surChangement(() => {
      throw new Error("boum");
    });
    const bon = vi.fn();
    c.surChangement(bon);
    bus(evt("x", 1, 1));
    expect(bon).toHaveBeenCalledTimes(1);
    expect(signaux("erreur")).toHaveLength(1);
  });

  it("relit les derniers événements, 100 par défaut", async () => {
    const p = pont.binome.historique("x");
    void pont.binome.historique("x", 5);
    expect(appels()).toEqual([
      { binome: 1, n: 1, op: "bus.historique", args: { sujet: "x", nombre: 100 } },
      { binome: 1, n: 2, op: "bus.historique", args: { sujet: "x", nombre: 5 } },
    ]);
    repondre(1, [evt("x", 1, "a")]);
    await expect(p).resolves.toEqual([evt("x", 1, "a")]);
  });

  it("pose une question et rend la réponse, ou l'erreur", async () => {
    const p = pont.binome.appeler("calcul", { a: 1 }, { delai: 500, portee: "projet" });
    const q = pont.binome.appeler("calcul");
    expect(appels()).toEqual([
      { binome: 1, n: 1, op: "bus.appeler", args: { sujet: "calcul", donnees: { a: 1 }, delai: 500, portee: "projet" } },
      { binome: 1, n: 2, op: "bus.appeler", args: { sujet: "calcul", donnees: null, delai: undefined, portee: undefined } },
    ]);
    repondre(1, 3);
    refuser(2, "Pas de réponse");
    await expect(p).resolves.toBe(3);
    await expect(q).rejects.toThrow("Pas de réponse");
  });

  it("appelle son back-end", async () => {
    const p = pont.binome.backend.appeler("analyser", { a: 1 }, { delai: 500 });
    const q = pont.binome.backend.appeler("analyser");
    expect(appels()).toEqual([
      { binome: 1, n: 1, op: "backend.appeler", args: { nom: "analyser", donnees: { a: 1 }, delai: 500 } },
      { binome: 1, n: 2, op: "backend.appeler", args: { nom: "analyser", donnees: null, delai: undefined } },
    ]);
    repondre(1, 3);
    refuser(2, "KeyError: 'a'");
    await expect(p).resolves.toBe(3);
    await expect(q).rejects.toThrow("KeyError: 'a'");
  });

  it("répond aux questions du sujet, que les abonnés ordinaires ne voient pas", async () => {
    const abonne = vi.fn();
    void pont.binome.ecouter("calcul", abonne);
    const f = vi.fn(async (d: unknown) => ((d as { a: number }).a += 1));
    const p = pont.binome.repondre("calcul", f);
    expect(appels()[1]).toEqual({ binome: 1, n: 2, op: "bus.ecouter", args: { sujet: "calcul" } });
    repondre(2, evt("calcul", 1, "une valeur gardée"));
    const fin = await p;
    expect(f).not.toHaveBeenCalled();
    const question = { ...evt("calcul", 7, { a: 1 }), appel: true };
    bus(question);
    await attendre();
    expect(f).toHaveBeenCalledWith({ a: 2 }, question);
    expect(appels()[2]).toEqual({ binome: 1, n: 3, op: "bus.repondre", args: { appel: 7, donnees: 2 } });
    expect(abonne).not.toHaveBeenCalled();
    bus({ ...evt("autre", 8, 1), appel: true });
    bus(evt("calcul", 9, "un événement ordinaire"));
    await attendre();
    expect(f).toHaveBeenCalledTimes(1);
    expect(abonne).toHaveBeenCalledTimes(1);
    fin();
    const avant = appels().length;
    bus({ ...evt("calcul", 10, { a: 1 }), appel: true });
    await attendre();
    expect(f).toHaveBeenCalledTimes(1);
    // Sans répondeur, la carte se tait : une autre peut répondre.
    expect(appels()).toHaveLength(avant);
  });

  it("une réponse vide vaut null, une erreur part vers celui qui demande", async () => {
    void pont.binome.repondre("vide", () => undefined);
    void pont.binome.repondre("erreur", () => {
      throw new Error("pièce inconnue");
    });
    void pont.binome.repondre("texte", () => Promise.reject({ code: 4 }));
    for (const [i, s] of ["vide", "erreur", "texte"].entries()) bus({ ...evt(s, i + 1, 0), appel: true });
    await attendre();
    const args = appels().filter((a) => (a as { op: string }).op === "bus.repondre").map((a) => (a as { args: unknown }).args);
    expect(args).toHaveLength(3);
    expect(args).toEqual(
      expect.arrayContaining([
        { appel: 1, donnees: null },
        { appel: 2, erreur: "pièce inconnue" },
        { appel: 3, erreur: '{"code":4}' },
      ]),
    );
    expect(signaux("erreur")).toEqual([]);
  });

  it("le dernier répondeur du sujet l'emporte ; retirer l'ancien ne le touche pas", async () => {
    const [a, b] = [vi.fn(), vi.fn()];
    const pa = pont.binome.repondre("q", a);
    void pont.binome.repondre("q", b);
    repondre(1, null);
    (await pa)();
    bus({ ...evt("q", 1, 0), appel: true });
    await attendre();
    expect([a.mock.calls.length, b.mock.calls.length]).toEqual([0, 1]);
  });

  it("un sujet non déclaré : la promesse est rejetée, rien ne répond", async () => {
    const rejets = vi.fn();
    window.addEventListener("unhandledrejection", rejets);
    const f = vi.fn();
    const p = pont.binome.repondre("q", f);
    void pont.binome.repondre("r", f);
    refuser(1, "La carte n'écoute pas « q »");
    refuser(2, "La carte n'écoute pas « r »");
    await expect(p).rejects.toThrow("La carte n'écoute pas « q »");
    bus({ ...evt("q", 1, 0), appel: true });
    await vi.advanceTimersByTimeAsync(10);
    window.removeEventListener("unhandledrejection", rejets);
    expect(f).not.toHaveBeenCalled();
    expect(rejets).not.toHaveBeenCalled();
  });
});

const fichiers = (chemins: unknown) => depuisParent({ binome: 1, evenement: "fichiers", chemins });
const octets = (b: unknown) => [...new Uint8Array(b as ArrayBuffer)];

describe("les fichiers", () => {
  it("lit un texte ou des octets passés par l'interface", async () => {
    const t = pont.binome.fichiers.lire("notes/a.md");
    expect(appels()).toEqual([{ binome: 1, n: 1, op: "fichiers.lire", args: { chemin: "notes/a.md" } }]);
    depuisParent({ binome: 1, n: 1, ok: true, valeur: { sorte: "texte", texte: "# Bonjour" } });
    await expect(t).resolves.toBe("# Bonjour");
    const b = pont.binome.fichiers.lire("img/p.png");
    depuisParent({ binome: 1, n: 2, ok: true, valeur: { sorte: "binaire", base64: "AAH/" } });
    const lu = await b;
    expect(lu).toBeInstanceOf(ArrayBuffer);
    expect(octets(lu)).toEqual([0, 1, 255]);
  });

  it("lit un gros fichier par son adresse, sans postMessage", async () => {
    const charger = vi.fn(async (url: string) =>
      url.includes("absent")
        ? new Response("", { status: 404 })
        : new Response(url.includes("bin") ? new Uint8Array([7, 8]) : "gros texte", { status: 200 }),
    );
    pont.arreter();
    pont = installerPont(init(), { fenetre: window, parent, charger });
    const t = pont.binome.fichiers.lire("meca/gros.step");
    depuisParent({ binome: 1, n: 1, ok: true, valeur: { sorte: "url", url: "/f/j/projet/meca/gros.step", taille: 9, texte: true } });
    await expect(t).resolves.toBe("gros texte");
    expect(charger).toHaveBeenCalledWith(new URL("/f/j/projet/meca/gros.step", window.location.href).href);
    const b = pont.binome.fichiers.lire("meca/gros.bin");
    depuisParent({ binome: 1, n: 2, ok: true, valeur: { sorte: "url", url: "/f/j/projet/meca/gros.bin", taille: 2, texte: false } });
    expect(octets(await b)).toEqual([7, 8]);
    const absent = pont.binome.fichiers.lire("absent");
    depuisParent({ binome: 1, n: 3, ok: true, valeur: { sorte: "url", url: "/f/j/projet/absent", taille: 2, texte: true } });
    await expect(absent).rejects.toThrow("Lecture impossible : « absent » (404).");
  });

  it("par défaut, charge avec le fetch de la fenêtre", async () => {
    const fetch = vi.fn(async () => new Response("x", { status: 200 }));
    pont.arreter();
    pont = installerPont(init(), { fenetre: { ...window, MutationObserver, Element, fetch, addEventListener: window.addEventListener.bind(window), removeEventListener: window.removeEventListener.bind(window), document, console: window.console, location: window.location } as unknown as Fenetre, parent });
    const t = pont.binome.fichiers.lire("a");
    pont.recevoir({ data: { binome: 1, n: 1, ok: true, valeur: { sorte: "url", url: "/f/a", texte: true } }, source: parent });
    await expect(t).resolves.toBe("x");
    expect(fetch).toHaveBeenCalledTimes(1);
  });

  it("dépose un document, quel que soit son contenu", async () => {
    const depose = async (n: number, contenu: Parameters<typeof pont.binome.documents.deposer>[0], options?: { nom?: string; type?: string }) => {
      const p = pont.binome.documents.deposer(contenu, options);
      const envoi = appels()[n - 1] as { op: string; args: { contenu: Blob; nom: string; type: string } };
      const reference = { document: `e${n}`, nom: "x", type: "y", taille: 1 };
      depuisParent({ binome: 1, n, ok: true, valeur: reference });
      await expect(p).resolves.toEqual(reference);
      expect(envoi.op).toBe("documents.deposer");
      expect(envoi.args.contenu).toBeInstanceOf(Blob);
      const { contenu: blob, ...reste } = envoi.args;
      return [blob.size, reste];
    };
    expect(await depose(1, "été")).toEqual([5, { nom: "document", type: "text/plain" }]);
    expect(await depose(2, new Uint8Array([1, 2]))).toEqual([2, { nom: "document", type: "" }]);
    expect(await depose(3, new Uint8Array([1, 2, 3]).buffer)).toEqual([3, { nom: "document", type: "" }]);
    expect(await depose(4, new File(["abcd"], "a.png", { type: "image/png" }))).toEqual([4, { nom: "a.png", type: "image/png" }]);
    expect(await depose(5, new Blob(["a"]))).toEqual([1, { nom: "document", type: "" }]);
    expect(await depose(6, new File(["a"], "a.png", { type: "image/png" }), { nom: "b", type: "t" })).toEqual([1, { nom: "b", type: "t" }]);
    await expect(pont.binome.documents.deposer({} as Blob)).rejects.toThrow(
      "Le contenu doit être un texte, un Blob, un ArrayBuffer ou un tableau d'octets.",
    );
    expect(appels()).toHaveLength(6);
  });

  it("donne l'adresse d'un document et le lit", async () => {
    const charger = vi.fn(async (url: string) =>
      url.includes("absent") ? new Response("", { status: 404 }) : new Response(new Uint8Array([7, 8]), { status: 200 }),
    );
    pont.arreter();
    pont = installerPont(init(), { fenetre: window, parent, charger });
    const reference = { document: "e1", nom: "a.bin", type: "image/png", taille: 2 };
    const u = pont.binome.documents.url(reference);
    expect(appels()).toEqual([{ binome: 1, n: 1, op: "documents.url", args: { document: "e1", nom: "a.bin", type: "image/png" } }]);
    depuisParent({ binome: 1, n: 1, ok: true, valeur: { url: "/d/j/e1/a.bin" } });
    const adresse = new URL("/d/j/e1/a.bin", window.location.href).href;
    await expect(u).resolves.toBe(adresse);
    const l = pont.binome.documents.lire(reference);
    depuisParent({ binome: 1, n: 2, ok: true, valeur: { url: "/d/j/e1/a.bin" } });
    expect(octets(await l)).toEqual([7, 8]);
    expect(charger).toHaveBeenCalledWith(adresse);
    const absent = pont.binome.documents.lire({ ...reference, nom: "absent" });
    depuisParent({ binome: 1, n: 3, ok: true, valeur: { url: "/d/j/e1/absent" } });
    await expect(absent).rejects.toThrow("Lecture impossible : « absent » (404).");
  });

  it("donne l'adresse d'un fichier et liste ceux d'un motif", async () => {
    const u = pont.binome.fichiers.url("img/p.png");
    expect(appels()).toEqual([{ binome: 1, n: 1, op: "fichiers.url", args: { chemin: "img/p.png" } }]);
    depuisParent({ binome: 1, n: 1, ok: true, valeur: { url: "/f/j/projet/img/p.png" } });
    await expect(u).resolves.toBe(new URL("/f/j/projet/img/p.png", window.location.href).href);
    const l = pont.binome.fichiers.lister("img/*");
    expect(appels()[1]).toEqual({ binome: 1, n: 2, op: "fichiers.lister", args: { motif: "img/*" } });
    depuisParent({ binome: 1, n: 2, ok: true, valeur: { fichiers: [{ chemin: "img/p.png", taille: 3 }] } });
    await expect(l).resolves.toEqual([{ chemin: "img/p.png", taille: 3 }]);
  });

  it("écrit un texte, ou des octets en base64", async () => {
    const t = pont.binome.fichiers.ecrire("out/a.json", "{}");
    expect(appels()).toEqual([{ binome: 1, n: 1, op: "fichiers.ecrire", args: { chemin: "out/a.json", texte: "{}" } }]);
    depuisParent({ binome: 1, n: 1, ok: true, valeur: null });
    await expect(t).resolves.toBeNull();
    void pont.binome.fichiers.ecrire("out/b", new Uint8Array([0, 1, 255]).buffer);
    void pont.binome.fichiers.ecrire("out/c", new Uint8Array([9, 0, 0, 9]).subarray(1, 3));
    expect(appels().slice(1)).toEqual([
      { binome: 1, n: 2, op: "fichiers.ecrire", args: { chemin: "out/b", base64: "AAH/" } },
      { binome: 1, n: 3, op: "fichiers.ecrire", args: { chemin: "out/c", base64: "AAA=" } },
    ]);
    await expect(pont.binome.fichiers.ecrire("out/d", 3 as unknown as string)).rejects.toThrow(
      "Le contenu doit être un texte, un ArrayBuffer ou un tableau d'octets.",
    );
    expect(appels()).toHaveLength(3);
  });

  it("suit les changements d'un motif, filtrés par l'expression du moteur", async () => {
    const vus: unknown[] = [];
    const p = pont.binome.fichiers.surChangement("notes/*.md", (c) => vus.push(c));
    expect(appels()).toEqual([{ binome: 1, n: 1, op: "fichiers.motif", args: { motif: "notes/*.md" } }]);
    depuisParent({ binome: 1, n: 1, ok: true, valeur: { motif: "notes/*.md", expression: "^notes/[^/]*\\.md$" } });
    const fin = await p;
    const tout = vi.fn();
    const pt = pont.binome.fichiers.surChangement("**", tout);
    depuisParent({ binome: 1, n: 2, ok: true, valeur: { motif: "**", expression: "^.*$" } });
    await pt;
    fichiers([
      { chemin: "notes/a.md", existe: true },
      { chemin: "notes/a.txt", existe: true },
      { chemin: "notes/sous/b.md", existe: false },
    ]);
    expect(vus).toEqual([[{ chemin: "notes/a.md", existe: true }]]);
    expect(tout).toHaveBeenCalledTimes(1);
    // Rien qui corresponde : l'abonné n'est pas appelé.
    fichiers([{ chemin: "autre.txt", existe: true }]);
    expect(vus).toHaveLength(1);
    expect(tout).toHaveBeenCalledTimes(2);
    // Une copie, et des messages mal formés ignorés.
    (vus[0] as { chemin: string }[])[0].chemin = "x";
    fichiers(null);
    fichiers([null, { chemin: 3 }]);
    // Un autre événement qui porterait des chemins n'est pas un changement de fichiers.
    depuisParent({ binome: 1, evenement: "autre", chemins: [{ chemin: "notes/e.md", existe: true }] });
    expect(vus).toHaveLength(1);
    fichiers([{ chemin: "notes/c.md", existe: true }]);
    expect(vus[1]).toEqual([{ chemin: "notes/c.md", existe: true }]);
    fin();
    fichiers([{ chemin: "notes/d.md", existe: true }]);
    expect(vus).toHaveLength(2);
  });

  it("un motif refusé rejette et ne reçoit rien", async () => {
    const f = vi.fn();
    const p = pont.binome.fichiers.surChangement("a/{b", f);
    depuisParent({ binome: 1, n: 1, ok: false, erreur: "Accolade non fermée" });
    await expect(p).rejects.toThrow("Accolade non fermée");
    fichiers([{ chemin: "a/b", existe: true }]);
    expect(f).not.toHaveBeenCalled();
  });

  it("un abonné qui plante est signalé", async () => {
    const p = pont.binome.fichiers.surChangement("**", () => {
      throw new Error("boum");
    });
    depuisParent({ binome: 1, n: 1, ok: true, valeur: { expression: "^.*$" } });
    await p;
    fichiers([{ chemin: "a", existe: true }]);
    expect(signaux("erreur")).toEqual([{ binome: 1, signal: "erreur", erreur: expect.objectContaining({ message: "Error: boum", champ: "js" }) }]);
  });
});

describe("Échap", () => {
  it("dit à l'interface Ctrl+Z pressé hors d'un champ", () => {
    const presser = (init: KeyboardEventInit, cible: EventTarget = document.body) => {
      const e = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
      cible.dispatchEvent(e);
      return e.defaultPrevented;
    };
    expect(presser({ key: "z", ctrlKey: true })).toBe(true);
    expect([signaux("annuler").length, signaux("retablir").length]).toEqual([1, 0]);
    expect(presser({ key: "Z", metaKey: true, shiftKey: true })).toBe(true);
    expect(presser({ key: "y", ctrlKey: true })).toBe(true);
    expect([signaux("annuler").length, signaux("retablir").length]).toEqual([1, 2]);
    expect(presser({ key: "z" })).toBe(false);
    expect(presser({ key: "a", ctrlKey: true })).toBe(false);
    // Visant la fenêtre elle-même, sans élément.
    expect(presser({ key: "z", ctrlKey: true }, window)).toBe(true);
    for (const sorte of ["input", "textarea", "select"]) {
      const champ = document.body.appendChild(document.createElement(sorte));
      expect(presser({ key: "z", ctrlKey: true }, champ)).toBe(false);
      champ.remove();
    }
    // La carte s'en est déjà servie.
    const siennes = document.body.appendChild(document.createElement("div"));
    siennes.addEventListener("keydown", (e) => e.preventDefault());
    presser({ key: "z", ctrlKey: true }, siennes);
    siennes.remove();
    expect([signaux("annuler").length, signaux("retablir").length]).toEqual([2, 2]);
  });

  it("suit les touches que l'humain a réglées pour annuler et rétablir", () => {
    depuisParent({ binome: 1, evenement: "touches", touches: { annuler: ["Alt+U"], retablir: ["Alt+R"] } });
    const presser = (key: string, init: KeyboardEventInit) => document.body.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }));
    presser("z", { ctrlKey: true });
    expect(signaux("annuler")).toEqual([]);
    presser("u", { altKey: true });
    presser("r", { altKey: true });
    expect([signaux("annuler").length, signaux("retablir").length]).toEqual([1, 1]);
  });

  it("prévient d'un travail pas enregistré", () => {
    pont.binome.travail(true);
    pont.binome.travail(undefined as unknown as boolean);
    expect(signaux("travail")).toEqual([
      { binome: 1, signal: "travail", enCours: true },
      { binome: 1, signal: "travail", enCours: false },
    ]);
  });

  it("rend la carte à sa taille, même quand elle a le focus", () => {
    // Les autres touches restent à la carte.
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "a" }));
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    expect(signaux("echap")).toEqual([]);
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    expect(signaux("echap")).toEqual([{ binome: 1, signal: "echap" }]);
    pont.arreter();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    expect(signaux("echap")).toHaveLength(1);
  });
});

describe("le thème", () => {
  it("donne son nom, s'il est sombre, et suit ses changements sans recharger", () => {
    expect(pont.binome.theme.nom).toBe("encre");
    expect(pont.binome.theme.sombre).toBe(true);
    const vus: string[] = [];
    const fin = pont.binome.theme.surChangement((t) => vus.push(`${t.nom} ${t.sombre}`));
    depuisParent({ binome: 1, evenement: "theme", theme: { nom: "papier", accent: null } });
    expect(document.documentElement.getAttribute("data-theme")).toBe("papier");
    expect(pont.binome.theme.nom).toBe("papier");
    expect(pont.binome.theme.sombre).toBe(false);
    depuisParent({ binome: 1, evenement: "theme", theme: { nom: "systeme", accent: null } });
    expect(document.documentElement.hasAttribute("data-theme")).toBe(false);
    expect(vus).toEqual(["papier false", "systeme false"]);
    fin();
    depuisParent({ binome: 1, evenement: "theme", theme: { nom: "encre", accent: null } });
    expect(vus).toHaveLength(2);
    // Sans nom, le thème reste ; un autre événement n'y touche pas.
    depuisParent({ binome: 1, evenement: "theme", theme: { accent: null } });
    expect(pont.binome.theme.nom).toBe("encre");
    depuisParent({ binome: 1, evenement: "autre", theme: { nom: "papier" } });
    expect(pont.binome.theme.nom).toBe("encre");
    expect(document.documentElement.getAttribute("data-theme")).toBe("encre");
  });

  it("seul le thème système demande au navigateur", () => {
    pont.arreter();
    const sombre = { MutationObserver, Element, matchMedia: () => ({ matches: true }), addEventListener: () => {}, removeEventListener: () => {}, document, console };
    pont = installerPont({ ...init(), theme: "papier" }, { fenetre: sombre as unknown as Fenetre, parent });
    expect(pont.binome.theme.sombre).toBe(false);
    pont.arreter();
    // Sans matchMedia, le système compte pour clair.
    const sans = { MutationObserver, Element, addEventListener: () => {}, removeEventListener: () => {}, document, console };
    pont = installerPont({ ...init(), theme: "systeme" }, { fenetre: sans as unknown as Fenetre, parent });
    expect(pont.binome.theme.sombre).toBe(false);
  });

  it("le thème système suit le navigateur", () => {
    pont.arreter();
    const fenetre = {
      MutationObserver,
      Element,
      matchMedia: (q: string) => ({ matches: q === "(prefers-color-scheme: dark)" }),
      addEventListener: () => {},
      removeEventListener: () => {},
      document,
      console,
    } as unknown as Fenetre;
    pont = installerPont({ ...init(), theme: "systeme" }, { fenetre, parent });
    expect(pont.binome.theme.sombre).toBe(true);
    expect(pont.binome.theme.nom).toBe("systeme");
  });

  it("connaît les propriétés de l'accent de l'interface", () => {
    // Le pont n'importe rien (script autonome) : sa liste doit rester la même.
    expect(PROPRIETES_ACCENT).toEqual(PROPRIETES);
  });

  it("pose l'accent du projet, et le retire", () => {
    const style = document.documentElement.style;
    depuisParent({
      binome: 1,
      evenement: "theme",
      theme: { nom: "encre", accent: { "--accent-surface": "#123456", "--on-accent": "#ffffff", "--autre": "red" } },
    });
    expect(style.getPropertyValue("--accent-surface")).toBe("#123456");
    expect(style.getPropertyValue("--on-accent")).toBe("#ffffff");
    expect(style.getPropertyValue("--autre")).toBe("");
    depuisParent({ binome: 1, evenement: "theme", theme: { nom: "encre", accent: null } });
    expect(style.getPropertyValue("--accent-surface")).toBe("");
  });

  it("donne la valeur calculée d'un jeton", () => {
    const vu: string[] = [];
    const avant = document.body.children.length;
    const calcul = vi.spyOn(window, "getComputedStyle").mockImplementation((el: Element) => {
      // La sonde est dans la page pendant le calcul (sinon pas de style calculé).
      vu.push(`${(el as HTMLElement).style.color} ${el.isConnected}`);
      return { color: "rgb(1, 2, 3)" } as CSSStyleDeclaration;
    });
    expect(pont.binome.theme.couleur("accent-surface")).toBe("rgb(1, 2, 3)");
    expect(pont.binome.theme.couleur("--text")).toBe("rgb(1, 2, 3)");
    expect(pont.binome.theme.couleur("ma--teinte")).toBe("rgb(1, 2, 3)");
    expect(vu).toEqual(["var(--accent-surface) true", "var(--text) true", "var(--ma--teinte) true"]);
    expect(document.body.children.length).toBe(avant);
    calcul.mockRestore();
  });
});

describe("les erreurs et le battement", () => {
  it("bat toutes les 500 ms, jusqu'à l'arrêt", () => {
    vi.advanceTimersByTime(1600);
    expect(signaux("battement")).toHaveLength(3);
    pont.arreter();
    vi.advanceTimersByTime(2000);
    expect(signaux("battement")).toHaveLength(3);
  });

  it("remonte une erreur avec sa ligne dans le champ", () => {
    const error = new TypeError("x is undefined");
    window.dispatchEvent(new ErrorEvent("error", { message: "Uncaught TypeError: x is undefined", lineno: 32, colno: 5, error, filename: "http://localhost:7071/c/b" }));
    expect(signaux("erreur")).toEqual([
      {
        binome: 1,
        signal: "erreur",
        erreur: { message: "Uncaught TypeError: x is undefined", champ: "js", ligne: 12, colonne: 5, pile: error.stack },
      },
    ]);
  });

  it("une erreur sans objet ni ligne garde son message", () => {
    window.dispatchEvent(new ErrorEvent("error", { message: "Script error." }));
    expect(signaux("erreur")[0]).toEqual({ binome: 1, signal: "erreur", erreur: { message: "Script error.", champ: "page" } });
  });

  it("remonte les promesses rejetées et console.error", () => {
    window.dispatchEvent(Object.assign(new Event("unhandledrejection"), { reason: new Error("refusée") }));
    window.dispatchEvent(Object.assign(new Event("unhandledrejection"), { reason: "texte" }));
    window.dispatchEvent(Object.assign(new Event("unhandledrejection"), { reason: { code: 3 } }));
    window.dispatchEvent(Object.assign(new Event("unhandledrejection"), { reason: { stack: "pas une erreur" } }));
    const original = vi.fn();
    pont.arreter();
    const fenetre = {
      MutationObserver,
      Element,
      console: { error: original },
      addEventListener: () => {},
      removeEventListener: () => {},
      document,
    } as unknown as Fenetre;
    pont = installerPont(init(), { fenetre, parent });
    fenetre.console.error("raté", { a: 1 }, 3);
    expect(original).toHaveBeenCalledWith("raté", { a: 1 }, 3);
    const e = signaux("erreur").map((m) => (m as { erreur: unknown }).erreur);
    expect(e).toStrictEqual([
      expect.objectContaining({ message: "Error: refusée", champ: "js", pile: expect.stringContaining("refusée") }),
      { message: "texte", champ: "js" },
      { message: '{"code":3}', champ: "js" },
      { message: '{"stack":"pas une erreur"}', champ: "js" },
      { message: 'raté {"a":1} 3', champ: "js" },
    ]);
    pont.arreter();
    fenetre.console.error("après");
    expect(original).toHaveBeenLastCalledWith("après");
    expect(signaux("erreur")).toHaveLength(5);
  });

  it("un objet impossible à écrire en JSON s'écrit quand même", () => {
    const boucle: Record<string, unknown> = {};
    boucle.moi = boucle;
    window.dispatchEvent(Object.assign(new Event("unhandledrejection"), { reason: boucle }));
    expect(signaux("erreur")).toEqual([{ binome: 1, signal: "erreur", erreur: { message: "[object Object]", champ: "js" } }]);
  });
});

describe("situer une ligne de la page", () => {
  const lignes = { html: 10, js: 20 };
  it("dans le js, le html ou la tête", () => {
    expect(situer(21, lignes, "")).toEqual({ champ: "js", ligne: 1 });
    expect(situer(20, lignes, "")).toEqual({ champ: "html", ligne: 10 });
    expect(situer(11, lignes, "")).toEqual({ champ: "html", ligne: 1 });
    expect(situer(10, lignes, "")).toEqual({ champ: "page", ligne: 10 });
    expect(situer(0, lignes, "")).toEqual({ champ: "page" });
    expect(situer(undefined, lignes, undefined)).toEqual({ champ: "page" });
  });
  it("dans une bibliothèque", () => {
    expect(situer(3, lignes, "http://localhost:7071/bibliotheques/d3.js")).toEqual({ champ: "bibliotheque", ligne: 3 });
  });
});

describe("la langue d'une carte", () => {
  const textes = { "Bonjour {nom}": "Hello {nom}", "{n} mot": { one: "a word", other: "{n} words" } };
  afterEach(() => (document.documentElement.lang = ""));

  const poser = (plus: Partial<Init> = {}) => {
    pont.arreter();
    return (pont = installerPont({ ...init(), ...plus }, { fenetre: window, parent }));
  };

  it("sans dictionnaire, rien ne change", () => {
    const { binome } = poser();
    expect([binome.langue, binome.region]).toEqual(["fr", "fr-FR"]);
    expect(binome.texte("Bonjour {nom}", { nom: "Léa" })).toBe("Bonjour Léa");
    expect(binome.accord(2, "{n} mot", "{n} mots")).toBe("2 mots");
  });

  it("avec le sien, ses textes et sa page suivent Binome", async () => {
    document.documentElement.lang = "en";
    const { binome } = poser({ textes: { ...textes, Ajouter: "Add" } });
    expect([binome.langue, binome.region]).toEqual(["en", "en-US"]);
    expect(binome.texte("Bonjour {nom}", { nom: "Léa" })).toBe("Hello Léa");
    expect([1, 2].map((n) => binome.accord(n, "{n} mot", "{n} mots"))).toEqual(["a word", "2 words"]);
    const bouton = document.createElement("button");
    bouton.textContent = "Ajouter";
    document.body.append(bouton);
    await Promise.resolve();
    expect(bouton.textContent).toBe("Add");
    pont.arreter();
    bouton.textContent = "Ajouter";
    document.body.append(document.createElement("i"));
    await Promise.resolve();
    expect(bouton.textContent).toBe("Ajouter");
    bouton.remove();
  });
});

describe("le script du pont", () => {
  // Un module partagé avec l'interface serait un fichier à part, que /pont.js
  // ne peut pas importer : l'isolement et le canal ne sont qu'à lui et
  // n'importent rien ; ce qui défile et les touches, partagés avec le canevas,
  // sont copiés par la construction.
  it("n'importe que ses propres modules, ce qui défile et les touches : /pont.js se construit seul", async () => {
    const { globSync, readFileSync } = await import("node:fs");
    const source = readFileSync("src/cartes/pont-carte.ts", "utf8");
    expect(source.match(/^import(?! type) .*$/gm)).toEqual([
      'import { SUITE_MS, peutDefiler } from "../defiler";',
      'import { type Traducteur, langue, region, traducteur } from "../langues/petit";',
      'import { pressee } from "../touches";',
      'import { type Canal, creerCanal } from "./canal";',
      'import { isoler } from "./isolement";',
      'import { type ModuleRust, type RustDeLaPage, creerRust } from "./module-rust";',
      'import { type Tunnel, creerTunnelsCarte } from "./tunnel-carte";',
      'import { traduirePage } from "./page-traduite";',
      'import { texte } from "./textes-pont";',
    ]);
    for (const copie of ["defiler", "touches"]) expect(readFileSync(`src/${copie}.ts`, "utf8")).not.toMatch(/^import(?! type)/m);
    // La construction copie dans /pont.js tout ce qu'il importe, de proche en proche.
    expect(readFileSync("vite.config.ts", "utf8")).toContain(String.raw`/\/cartes\/pont-entree\.ts$|\?pont$/.test(importer ?? "")`);
    // Les petits textes ne servent qu'à ce qui se construit à part.
    const imports = (f: string) => [...readFileSync(`src/${f}.ts`, "utf8").matchAll(/^import(?! type) .* from "(.*)";$/gm)].map((m) => m[1]);
    expect(imports("langues/petit")).toEqual([]);
    expect(imports("cartes/textes-pont")).toEqual(["../langues/petit", "./pont.en.json"]);
    const servis = globSync("src/**/*.{ts,tsx}").filter((f) => !f.endsWith(".test.ts") && /\/petit"/.test(readFileSync(f, "utf8")));
    expect(servis.filter((f) => !/^src\/(bibliotheques|fenetre)\//.test(f)).sort()).toEqual(["src/cartes/pont-carte.ts", "src/cartes/textes-pont.ts"]);
    for (const module of ["canal", "isolement", "module-rust", "page-traduite", "tunnel-carte"]) {
      expect(imports(`cartes/${module}`).filter((i) => i !== "./textes-pont")).toEqual([]);
      const autres = globSync("src/**/*.{ts,tsx}").filter((f) => !f.endsWith(".test.ts") && readFileSync(f, "utf8").includes(`/${module}"`));
      expect(autres).toEqual(["src/cartes/pont-carte.ts"]);
    }
    const entree = readFileSync("src/cartes/pont-entree.ts", "utf8");
    expect(entree.match(/^import .*$/gm)).toEqual(['import { type Binome, type Init, installerPont } from "./pont-carte";']);
  });
});

describe("la molette et le touchpad dans une carte", () => {
  /** Tourne sur `cible` ; rend faux si le navigateur ne doit plus rien en faire. */
  const rouler = (cible: Element, init: WheelEventInit) =>
    cible.dispatchEvent(new WheelEvent("wheel", { bubbles: true, cancelable: true, ...init }));
  const relayes = () => signaux("molette").map((m) => (m as { molette: unknown }).molette);
  const defilant = (haut = 300) => {
    const e = document.createElement("div");
    e.setAttribute("style", "overflow-y: auto");
    let fait = 0;
    Object.defineProperty(e, "clientHeight", { value: 100 });
    Object.defineProperty(e, "scrollHeight", { value: haut });
    Object.defineProperty(e, "scrollTop", { get: () => fait, set: (v) => (fait = v) });
    document.body.append(e);
    return e;
  };

  afterEach(() => (document.body.innerHTML = ""));

  it("remonte au canevas ce que la carte ne fait pas elle-même", () => {
    expect(rouler(document.body, { deltaX: 3, deltaY: 4, clientX: 10, clientY: 20 })).toBe(false);
    expect(relayes()).toStrictEqual([
      { deltaMode: 0, deltaX: 3, deltaY: 4, wheelDeltaY: undefined, ctrlKey: false, metaKey: false, x: 10, y: 20 },
    ]);
  });

  it("laisse à la carte ce qu'elle a retenu, même écouté après le pont", () => {
    const retenir = (e: Event) => e.preventDefault();
    window.addEventListener("wheel", retenir, { passive: false });
    rouler(document.body, { deltaY: 4 });
    rouler(document.body, { deltaY: -4, ctrlKey: true });
    window.removeEventListener("wheel", retenir);
    expect(relayes()).toEqual([]);
    // Et l'écouteur du pont repasse derrière à chaque fois.
    rouler(document.body, { deltaY: 4 });
    expect(relayes()).toHaveLength(1);
    window.addEventListener("wheel", retenir, { passive: false });
    rouler(document.body, { deltaY: 4 });
    window.removeEventListener("wheel", retenir);
    expect(relayes()).toHaveLength(1);
  });

  it("fait défiler ce qui peut l'être, sans pousser la vue une fois au bout", () => {
    const liste = defilant();
    vi.advanceTimersByTime(1000);
    expect(rouler(liste, { deltaY: 4 })).toBe(true);
    liste.scrollTop = 200;
    vi.advanceTimersByTime(SUITE_MS - 1);
    expect(rouler(liste, { deltaY: 4 })).toBe(false);
    expect(relayes()).toEqual([]);
    // Un nouveau geste, au bout : la vue bouge.
    vi.advanceTimersByTime(SUITE_MS);
    expect(rouler(liste, { deltaY: 4 })).toBe(false);
    expect(relayes()).toHaveLength(1);
    // Parti d'à côté, il continue sur la vue même par-dessus une liste.
    liste.scrollTop = 0;
    vi.advanceTimersByTime(SUITE_MS - 1);
    expect(rouler(liste, { deltaY: 4 })).toBe(false);
    expect(relayes()).toHaveLength(2);
  });

  it("un pincement zoome toujours le canevas, pas la page", () => {
    const liste = defilant();
    expect(rouler(liste, { deltaY: 4, ctrlKey: true })).toBe(false);
    expect(rouler(liste, { deltaY: -4, metaKey: true })).toBe(false);
    expect(relayes()).toEqual([
      expect.objectContaining({ ctrlKey: true, metaKey: false }),
      expect.objectContaining({ ctrlKey: false, metaKey: true }),
    ]);
  });

  it("n'écoute plus une fois arrêté", () => {
    pont.arreter();
    expect(rouler(document.body, { deltaY: 4 })).toBe(true);
    expect(relayes()).toEqual([]);
  });
});

describe("un tunnel", () => {
  const dits = () => envoyes.filter((m) => (m as { tunnel?: number }).tunnel);

  it("passe par le pont, et une erreur de la carte se signale", () => {
    const t = pont.binome.tunnel("ecran");
    expect(t.nom).toBe("ecran");
    expect(dits()).toEqual([{ binome: 1, tunnel: 1, ouvrir: "ecran" }]);
    t.surOuverture = () => { throw new Error("cassé"); };
    depuisParent({ binome: 1, tunnel: 1, ouvert: true });
    depuisParent({ binome: 1, tunnel: 1, refus: "Non." });
    expect(signaux("erreur").map((s) => (s as { erreur: { message: string; champ: string } }).erreur)).toMatchObject([
      { message: "Error: cassé", champ: "js" },
      { message: "Non.", champ: "js" },
    ]);
    void t.envoyer(new Uint8Array([1, 2]));
    const { octets, ...reste } = dits()[1] as { octets: ArrayBuffer };
    expect(reste).toEqual({ binome: 1, tunnel: 1, n: 1 });
    expect(parent.postMessage).toHaveBeenLastCalledWith(expect.anything(), "*", [octets]);
  });
});
