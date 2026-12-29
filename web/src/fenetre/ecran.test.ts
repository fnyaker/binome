// La page de l'écran d'une application à fenêtre, avec un faux noVNC : ce
// qu'elle dit de l'écran, comment elle se relie, et ce que tape un téléphone.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { RETOUR } from "./clavier";

const { FauxRFB } = vi.hoisted(() => {
  class FauxRFB extends EventTarget {
    static tous: FauxRFB[] = [];
    resizeSession = false;
    scaleViewport = false;
    background = "";
    touches: unknown[][] = [];
    constructor(
      readonly cible: HTMLElement,
      readonly url: string,
    ) {
      super();
      FauxRFB.tous.push(this);
    }
    sendKey(...t: unknown[]) {
      this.touches.push(t);
    }
  }
  return { FauxRFB };
});
vi.mock("@novnc/novnc", () => ({ default: FauxRFB }));

const PLUS_LA = "L'écran de l'application ne répond plus. Nouvel essai…";
const AUCUNE = "Aucune fenêtre ouverte : l'application tourne toujours. Relance-la pour la rouvrir.";

const demander = vi.fn();
/** Ce que répond le moteur : l'application a-t-elle une fenêtre ? */
const repond = (ouverte: unknown, ok = true) => demander.mockImplementation(async () => ({ ok, json: async () => ouverte }));
const dit = () => document.getElementById("dit")!.textContent;
const saisie = () => document.getElementById("saisie") as HTMLTextAreaElement;
const dernier = () => FauxRFB.tous.at(-1)!;
const passer = (ms = 0) => vi.advanceTimersByTimeAsync(ms);
const arrive = async (quoi: "connect" | "disconnect", r = dernier()) => {
  r.dispatchEvent(new Event(quoi));
  await passer();
};
const taper = (texte: string) => {
  saisie().value = texte;
  saisie().dispatchEvent(new Event("input"));
};

beforeEach(async () => {
  vi.useFakeTimers();
  FauxRFB.tous = [];
  demander.mockReset();
  repond(true);
  vi.stubGlobal("fetch", demander);
  document.body.innerHTML =
    '<div id="ecran"></div><textarea id="saisie"></textarea><button id="clavier"></button><p id="dit">Connexion…</p>';
  vi.resetModules();
  await import("./ecran");
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  document.body.innerHTML = "";
});

describe("l'écran d'une application", () => {
  it("se relie au flux de sa page, à la taille de la carte", () => {
    expect(FauxRFB.tous).toHaveLength(1);
    const r = dernier();
    expect(r.cible).toBe(document.getElementById("ecran"));
    expect(r.url).toBe(`ws://${location.host}/flux`);
    expect([r.resizeSession, r.scaleViewport, r.background]).toEqual([true, true, "transparent"]);
    expect(dit()).toBe("Connexion…");
  });

  it("se tait une fois reliée, sans attendre de savoir s'il y a une fenêtre", async () => {
    demander.mockReturnValue(new Promise(() => {}));
    await arrive("connect");
    expect(dit()).toBe("");
    expect(demander).toHaveBeenCalledExactlyOnceWith("/fenetre");
  });

  it("dit dès l'arrivée qu'aucune fenêtre n'est ouverte, puis se tait quand elle revient", async () => {
    repond(false);
    await arrive("connect");
    expect(dit()).toBe(AUCUNE);
    repond(true);
    await passer(1999);
    expect(dit()).toBe(AUCUNE);
    await passer(1);
    expect(dit()).toBe("");
  });

  it("garde ce qu'elle disait quand le moteur ne répond pas", async () => {
    repond(false);
    await arrive("connect");
    repond(true, false);
    await passer(2000);
    expect(dit()).toBe(AUCUNE);
    demander.mockRejectedValue(new TypeError("coupé"));
    await passer(2000);
    expect(dit()).toBe(AUCUNE);
    // La réponse s'est coupée au milieu.
    demander.mockResolvedValue({ ok: true, json: () => Promise.reject(new SyntaxError("coupé")) });
    await passer(2000);
    expect(dit()).toBe(AUCUNE);
  });

  it("ne parle pas de fenêtre avant d'être reliée", async () => {
    repond(false);
    await passer(2000);
    expect(dit()).toBe("Connexion…");
  });

  it("dit la coupure et se relie une seconde après", async () => {
    await arrive("connect");
    await arrive("disconnect");
    expect(dit()).toBe(PLUS_LA);
    await passer(999);
    expect(FauxRFB.tous).toHaveLength(1);
    await passer(1);
    expect(FauxRFB.tous).toHaveLength(2);
    // Le moteur répond encore, mais l'écran, lui, n'est pas revenu.
    await passer(2000);
    expect(dit()).toBe(PLUS_LA);
    await arrive("connect");
    expect(dit()).toBe("");
  });

  it("une réponse arrivée après la coupure ne l'efface pas", async () => {
    let lire = (_: boolean) => {};
    demander.mockResolvedValue({ ok: true, json: () => new Promise((r) => (lire = r)) });
    await arrive("connect");
    await arrive("disconnect");
    lire(true);
    await passer();
    expect(dit()).toBe(PLUS_LA);
  });
});

describe("le clavier d'un téléphone", () => {
  it("envoie à l'application ce qui change dans le champ", async () => {
    await arrive("connect");
    taper("ab");
    taper("ac");
    expect(dernier().touches).toEqual([[0x61, null], [0x62, null], [RETOUR, null], [0x63, null]]);
  });

  it("perd ce qui se tape sans écran, sans le renvoyer après", async () => {
    taper("a");
    await arrive("connect");
    taper("ab");
    expect(dernier().touches).toEqual([[0x62, null]]);
    await arrive("disconnect");
    taper("abc");
    expect(dernier().touches).toHaveLength(1);
  });

  it("son bouton ouvre un champ vide, sans rien effacer dans l'application", async () => {
    await arrive("connect");
    taper("ab");
    document.getElementById("clavier")!.click();
    expect(saisie().value).toBe("");
    expect(document.activeElement).toBe(saisie());
    expect(dernier().touches).toHaveLength(2);
    taper("c");
    expect(dernier().touches.slice(2)).toEqual([[0x63, null]]);
  });

  it("ne dit rien des fenêtres quand le moteur ne sait pas répondre", async () => {
    await arrive("connect");
    repond(false, false);
    await passer(2000);
    expect(dit()).toBe("");
    demander.mockImplementation(async () => {
      throw new Error("coupé");
    });
    await passer(2000);
    expect(dit()).toBe("");
  });
});

it("en anglais, traduit ce qui est écrit dans la page, et rien ne reste en français", async () => {
  document.documentElement.lang = "en";
  const { lireDuDepot } = await import("../../essais/depot");
  const page = lireDuDepot("crates/binome-server/src/recettes/ecran.html").toString();
  document.body.innerHTML = page.replace(/<style>[^]*?<\/style>|<script[^>]*><\/script>/g, "");
  vi.resetModules();
  await import("./ecran");
  document.documentElement.lang = "";
  const { default: en } = await import("./ecran.en.json");
  expect(document.title).toBe("App screen");
  expect(saisie().getAttribute("aria-label")).toBe("Type in the app");
  expect(document.getElementById("clavier")!.textContent).toBe("Keyboard");
  expect(dit()).toBe("Connecting to the app screen…");
  for (const cle of ["<title>", 'aria-label="', '<button id="clavier" type="button">', '<p id="dit" role="status">']) {
    const texte = page.split(cle)[1].split(/["<]/)[0];
    expect(Object.keys(en)).toContain(texte);
  }
});
