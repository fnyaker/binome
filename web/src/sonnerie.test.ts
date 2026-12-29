import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { api } from "./api";
import { sonnerieAllumee } from "./notifications";
import { allumerSonnerie, entretenirSonnerie, essayerSonnerie, eteindreSonnerie, sonneriePossible, suivreRegard, toutEteindre } from "./sonnerie";

// Une clé en base64url, avec les deux caractères qui le distinguent.
const CLE = "BP-_AQ";
const OCTETS = new Uint8Array([4, 255, 191, 1]);

class FauxAbonnement {
  static n = 0;
  endpoint = `https://service/${++FauxAbonnement.n}`;
  unsubscribe = vi.fn(async () => {
    if (gestion.present === this) gestion.present = null;
    return true;
  });
  constructor(readonly options: { applicationServerKey: ArrayBuffer | null }) {}
  toJSON = () => ({ keys: { p256dh: "p", auth: "a" } });
}

const gestion = {
  present: null as FauxAbonnement | null,
  getSubscription: vi.fn(async () => gestion.present),
  subscribe: vi.fn(async (o: { userVisibleOnly: boolean; applicationServerKey: Uint8Array<ArrayBuffer> }) => {
    expect(o.userVisibleOnly).toBe(true);
    return (gestion.present = new FauxAbonnement({ applicationServerKey: o.applicationServerKey.buffer }));
  }),
};
let installe: object | undefined;
const sw = { getRegistration: async () => installe, ready: Promise.resolve({ pushManager: gestion }) };
const permission = vi.fn(async () => "granted");
const moteur = { cle: CLE, abonnements: [] as { adresse: string; erreur: string | null }[] };

beforeEach(() => {
  localStorage.clear();
  installe = {};
  gestion.present = null;
  moteur.abonnements = [];
  vi.stubGlobal("isSecureContext", true);
  vi.stubGlobal("PushManager", class {});
  vi.stubGlobal("Notification", Object.assign(class {}, { permission: "granted", requestPermission: permission }));
  Object.defineProperty(navigator, "serviceWorker", { value: sw, configurable: true });
  vi.spyOn(api.sonnerie, "etat").mockImplementation(async () => moteur);
  vi.spyOn(api.sonnerie, "abonner").mockImplementation(async (a) => void moteur.abonnements.push({ adresse: a.adresse, erreur: null }));
  vi.spyOn(api.sonnerie, "desabonner").mockResolvedValue(undefined);
  vi.spyOn(api.sonnerie, "essayer").mockResolvedValue(undefined);
  vi.spyOn(api.sonnerie, "partir").mockReturnValue(undefined);
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.clearAllMocks();
  vi.unstubAllGlobals();
  Reflect.deleteProperty(navigator, "serviceWorker");
});

describe("prévenir cet appareil, Binome fermé", () => {
  it("demande une page sécurisée, un service worker, un service et des notifications", () => {
    expect(sonneriePossible()).toBe(true);
    vi.stubGlobal("isSecureContext", false);
    expect(sonneriePossible()).toBe(false);
    vi.stubGlobal("isSecureContext", true);
    Reflect.deleteProperty(globalThis, "PushManager");
    expect(sonneriePossible()).toBe(false);
    vi.stubGlobal("PushManager", class {});
    Reflect.deleteProperty(globalThis, "Notification");
    expect(sonneriePossible()).toBe(false);
    vi.stubGlobal("Notification", class {});
    Reflect.deleteProperty(navigator, "serviceWorker");
    expect(sonneriePossible()).toBe(false);
  });

  it("s'allume avec la clé du moteur, qui reçoit l'adresse et les clés", async () => {
    expect(sonnerieAllumee()).toBe(false);
    expect(await allumerSonnerie()).toBe(true);
    expect(new Uint8Array(gestion.present!.options.applicationServerKey!)).toEqual(OCTETS);
    expect(api.sonnerie.abonner).toHaveBeenCalledExactlyOnceWith({ adresse: gestion.present!.endpoint, p256dh: "p", auth: "a" });
    expect(sonnerieAllumee()).toBe(true);
  });

  it("un refus de l'humain, une panne du moteur ou un service worker absent la laissent éteinte", async () => {
    permission.mockResolvedValueOnce("denied");
    expect(await allumerSonnerie()).toBe(false);
    expect(api.sonnerie.etat).not.toHaveBeenCalled();
    vi.mocked(api.sonnerie.abonner).mockRejectedValueOnce(new Error("400 non"));
    await expect(allumerSonnerie()).rejects.toThrow("400 non");
    installe = undefined;
    await expect(allumerSonnerie()).rejects.toThrow("recharge la page");
    expect(sonnerieAllumee()).toBe(false);
  });

  it("garde l'abonnement fait avec la même clé, refait les autres", async () => {
    const bon = (gestion.present = new FauxAbonnement({ applicationServerKey: OCTETS.slice().buffer }));
    await allumerSonnerie();
    expect(gestion.present).toBe(bon);
    for (const cle of [null, new Uint8Array([4, 255, 191, 2]).buffer, new Uint8Array([4, 255, 191]).buffer]) {
      const autre = (gestion.present = new FauxAbonnement({ applicationServerKey: cle }));
      await allumerSonnerie();
      expect(autre.unsubscribe).toHaveBeenCalledOnce();
      expect(gestion.present).not.toBe(autre);
    }
  });

  it("s'éteint ici même si le moteur ne répond pas", async () => {
    await allumerSonnerie();
    const a = gestion.present!;
    vi.mocked(api.sonnerie.desabonner).mockRejectedValueOnce(new TypeError("hors ligne"));
    await eteindreSonnerie();
    expect(sonnerieAllumee()).toBe(false);
    expect(localStorage.getItem("binome.sonnerie")).toBeNull();
    expect(a.unsubscribe).toHaveBeenCalledOnce();
    expect(api.sonnerie.desabonner).toHaveBeenCalledExactlyOnceWith(a.endpoint);
    // Plus rien à retirer, ou plus de service worker : rien à dire.
    await eteindreSonnerie();
    installe = undefined;
    await eteindreSonnerie();
    expect(api.sonnerie.desabonner).toHaveBeenCalledOnce();
  });

  it("éteindre les notifications éteint aussi celles-ci", async () => {
    await allumerSonnerie();
    await toutEteindre();
    expect(localStorage.length).toBe(0);
    expect(gestion.present).toBeNull();
  });

  it("à l'ouverture, remet d'accord le navigateur et le moteur", async () => {
    expect(await entretenirSonnerie()).toBeNull();
    expect(api.sonnerie.etat).not.toHaveBeenCalled();
    await allumerSonnerie();
    const { endpoint } = gestion.present!;
    vi.mocked(api.sonnerie.abonner).mockClear();
    moteur.abonnements = [{ adresse: "https://service/autre", erreur: "pas lui" }, { adresse: endpoint, erreur: "Le service a répondu 403." }];
    expect(await entretenirSonnerie()).toBe("Le service a répondu 403.");
    expect(api.sonnerie.abonner).not.toHaveBeenCalled();
    // Le moteur l'a oublié ; puis le navigateur l'a perdu.
    moteur.abonnements = [];
    expect(await entretenirSonnerie()).toBeNull();
    expect(moteur.abonnements).toEqual([{ adresse: endpoint, erreur: null }]);
    gestion.present = null;
    await entretenirSonnerie();
    expect(moteur.abonnements.at(-1)!.adresse).toBe(gestion.present!.endpoint);
    vi.stubGlobal("isSecureContext", false);
    vi.mocked(api.sonnerie.etat).mockClear();
    expect(await entretenirSonnerie()).toBeNull();
    expect(api.sonnerie.etat).not.toHaveBeenCalled();
  });

  it("l'essai part à l'adresse de ce navigateur", async () => {
    await allumerSonnerie();
    await essayerSonnerie();
    expect(api.sonnerie.essayer).toHaveBeenCalledExactlyOnceWith(gestion.present!.endpoint);
  });

  it("dit au moteur quand l'écran ne montre plus Binome", async () => {
    let visible: DocumentVisibilityState = "hidden";
    vi.spyOn(document, "visibilityState", "get").mockImplementation(() => visible);
    const arreter = suivreRegard();
    const changer = () => document.dispatchEvent(new Event("visibilitychange"));
    changer();
    expect(api.sonnerie.partir).not.toHaveBeenCalled();
    await allumerSonnerie();
    changer();
    expect(api.sonnerie.partir).toHaveBeenCalledOnce();
    visible = "visible";
    changer();
    visible = "hidden";
    arreter();
    changer();
    expect(api.sonnerie.partir).toHaveBeenCalledOnce();
  });
});
