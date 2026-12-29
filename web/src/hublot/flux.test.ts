import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ERREURS_MAX, type NavigateurVideo } from "./decodeur";
import { ErreurHublot, RECU_MS, type Transport, creerFlux } from "./flux";
import type { Demande } from "./messages";

const texte = new TextEncoder();
const json = (sorte: number, o: unknown) => Uint8Array.from([sorte, ...texte.encode(JSON.stringify(o))]);
const u16 = (n: number) => [n >> 8, n & 255];
const u32 = (n: number) => [...u16(n >>> 16), ...u16(n & 65535)];
const EN_TETE = 15;
const jpeg = (numero: number, { l = 1280, h = 800, haut = 0, bande = 64, octets = [0xff, 0xd8] } = {}) =>
  Uint8Array.from([1, 2, 0, ...u32(numero), ...u16(l), ...u16(h), ...u16(haut), ...u16(bande), ...octets]);
const cleH264 = (numero: number) =>
  Uint8Array.from([1, 1, 1, ...u32(numero), ...u16(1280), ...u16(800), 0, 0, ...u16(800), 0, 0, 1, 0x67, 0x42, 0xc0, 0x32, 0]);

let demandes: Demande[];
let transport: Transport;
let toile: HTMLCanvasElement;
let dessin: { drawImage: ReturnType<typeof vi.fn> };
let h264: boolean;
/** Le prochain JPEG se lit-il ? */
let lisible: boolean;
let echecs: (() => void)[];
let navigateur: NavigateurVideo;
let flux: ReturnType<typeof creerFlux>;
const suites = { surEtat: vi.fn(), surPointeur: vi.fn(), surErreur: vi.fn(), surImage: vi.fn(), surFermeture: vi.fn() };

const recevoir = async (o: Uint8Array<ArrayBuffer>) => {
  transport.surMessage?.(o);
  await vi.advanceTimersByTimeAsync(0);
};
const passer = (ms: number) => vi.advanceTimersByTimeAsync(ms);
/** Ce qui est parti depuis la dernière fois. */
const parti = () => demandes.splice(0);
const cacher = (cachee: boolean) => {
  vi.spyOn(document, "hidden", "get").mockReturnValue(cachee);
  document.dispatchEvent(new Event("visibilitychange"));
};
const AUTO = { mode: "auto" } as const;
const REGARDER = { t: "regarder", codecs: ["h264", "jpeg"], qualite: AUTO };

beforeEach(() => {
  vi.resetAllMocks();
  vi.useFakeTimers();
  demandes = [];
  echecs = [];
  h264 = true;
  lisible = true;
  transport = {
    envoyer: (o) => {
      expect(o[0]).toBe(16);
      demandes.push(JSON.parse(new TextDecoder().decode(o.subarray(1))));
    },
    surMessage: null,
    surFermeture: null,
  };
  toile = document.createElement("canvas");
  dessin = { drawImage: vi.fn() };
  vi.spyOn(toile, "getContext").mockImplementation(() => dessin as never);
  navigateur = {
    VideoDecoder: class {
      static isConfigSupported = async () => ({ supported: h264 });
      constructor(s: VideoDecoderInit) {
        echecs.push(() => s.error(new DOMException("illisible")));
      }
      configure() {}
      decode() {}
      close() {}
    } as never,
    EncodedVideoChunk: class {} as never,
    createImageBitmap: async () => {
      if (!lisible) throw new Error("illisible");
      return { close: vi.fn() } as never;
    },
    maintenant: () => performance.now(),
  };
  URL.createObjectURL = vi.fn();
  URL.revokeObjectURL = vi.fn();
  flux = creerFlux({ transport, toile, ...suites }, navigateur);
});
afterEach(() => {
  flux.fermer();
  vi.restoreAllMocks();
  vi.useRealTimers();
});
/** Un flux neuf, qui ne connaît pas encore ses codecs. */
const refaire = () => {
  flux.fermer();
  flux = creerFlux({ transport, toile, ...suites }, navigateur);
};
/** Un flux qui regarde. */
const ouvrir = async () => {
  flux.regarder(AUTO);
  await passer(0);
  parti();
};

describe("regarder", () => {
  it("dit les codecs et la qualité une fois les codecs connus", async () => {
    refaire();
    flux.regarder(AUTO);
    expect(parti()).toEqual([]);
    await passer(0);
    expect(parti()).toEqual([REGARDER]);
  });

  it("rien ne part si l'on a arrêté entre-temps", async () => {
    refaire();
    flux.regarder(AUTO);
    flux.arreter();
    await passer(0);
    expect(parti()).toEqual([]);
  });

  it("une autre qualité se redemande sans arrêter", async () => {
    await ouvrir();
    const qualite = { mode: "manuelle", images: 30, debit: 4000, nettete: 25 } as const;
    flux.regarder(qualite);
    expect(parti()).toEqual([{ ...REGARDER, qualite }]);
  });

  it("prévient à chaque image dessinée", async () => {
    await ouvrir();
    expect(suites.surImage).not.toHaveBeenCalled();
    await recevoir(jpeg(1));
    expect(suites.surImage).toHaveBeenCalledOnce();
    refaire();
    // Sans personne à prévenir, l'image se dessine quand même.
    flux.fermer();
    flux = creerFlux({ transport, toile }, navigateur);
    await ouvrir();
    await recevoir(jpeg(2));
    await passer(RECU_MS);
    expect(parti()).toMatchObject([{ t: "recu", numero: 2 }]);
  });

  it("arrêter le dit une fois, et ne dessine plus ce qui arrive encore", async () => {
    await ouvrir();
    flux.arreter();
    flux.arreter();
    expect(parti()).toEqual([{ t: "arreter" }]);
    await recevoir(jpeg(1));
    await passer(RECU_MS);
    expect(vi.getTimerCount()).toBe(0);
    expect(dessin.drawImage).not.toHaveBeenCalled();
    expect(parti()).toEqual([]);
    flux.regarder(AUTO);
    expect(parti()).toEqual([REGARDER]);
  });

  it("une image qui se décodait à l'arrêt ne se dessine plus", async () => {
    let finir: (i: ImageBitmap) => void;
    navigateur.createImageBitmap = () => new Promise((r) => (finir = r));
    await ouvrir();
    await recevoir(jpeg(1));
    flux.arreter();
    const image = { close: vi.fn() };
    finir!(image as never);
    await passer(0);
    expect(image.close).toHaveBeenCalledOnce();
    expect(dessin.drawImage).not.toHaveBeenCalled();
  });

  it("s'arrête quand la page est cachée et reprend au retour", async () => {
    await ouvrir();
    cacher(true);
    expect(parti()).toEqual([{ t: "arreter" }]);
    const qualite = { mode: "manuelle", images: 5, debit: 0, nettete: 40 } as const;
    flux.regarder(qualite);
    expect(parti()).toEqual([]);
    cacher(false);
    expect(parti()).toEqual([{ ...REGARDER, qualite }]);
    // Rien n'a changé : rien ne part.
    cacher(false);
    expect(parti()).toEqual([]);
  });

  it("ne reprend pas au retour si personne ne regardait", async () => {
    await passer(0);
    cacher(true);
    cacher(false);
    expect(parti()).toEqual([]);
  });

  it("une page cachée dès le départ attend d'être vue", async () => {
    cacher(true);
    flux.regarder(AUTO);
    await passer(0);
    expect(parti()).toEqual([]);
    cacher(false);
    expect(parti()).toEqual([REGARDER]);
  });

  it("une toile sans dessin est une erreur, et rien n'est demandé", async () => {
    vi.spyOn(toile, "getContext").mockReturnValue(null);
    refaire();
    flux.regarder(AUTO);
    await passer(0);
    expect(suites.surErreur).toHaveBeenCalledExactlyOnceWith({ code: "toile" });
    expect(parti()).toEqual([]);
  });
});

describe("dessiner", () => {
  it("la toile prend la taille de l'écran, la bande sa place", async () => {
    await ouvrir();
    expect(toile.getContext).toHaveBeenCalledWith("2d", { alpha: false });
    await recevoir(jpeg(1, { haut: 128, bande: 32 }));
    expect([toile.width, toile.height]).toEqual([1280, 800]);
    expect(dessin.drawImage).toHaveBeenCalledExactlyOnceWith(expect.anything(), 0, 128, 1280, 32);
  });

  it("ne touche à la taille que si elle change : cela efface la toile", async () => {
    await ouvrir();
    const largeur = vi.spyOn(toile, "width", "set");
    const hauteur = vi.spyOn(toile, "height", "set");
    await recevoir(jpeg(1));
    await recevoir(jpeg(2));
    expect(largeur).toHaveBeenCalledOnce();
    expect(hauteur).toHaveBeenCalledOnce();
    await recevoir(jpeg(3, { l: 1920 }));
    await recevoir(jpeg(4, { l: 1920, h: 1080 }));
    expect([toile.width, toile.height]).toEqual([1920, 1080]);
  });

  it("un message mal formé est ignoré", async () => {
    await ouvrir();
    await recevoir(Uint8Array.from([9]));
    await recevoir(Uint8Array.from([]));
    expect(parti()).toEqual([]);
    expect(suites.surErreur).not.toHaveBeenCalled();
  });
});

describe("les erreurs de décodage", () => {
  const casser = async () => {
    await recevoir(cleH264(1));
    echecs[echecs.length - 1]();
  };

  it("demandent une image clé, puis passent au JPEG", async () => {
    await ouvrir();
    for (let i = 1; i < ERREURS_MAX; i++) {
      await casser();
      expect(parti()).toEqual([{ t: "cle" }]);
    }
    await casser();
    expect(parti()).toEqual([{ ...REGARDER, codecs: ["jpeg"] }]);
    expect(suites.surErreur).not.toHaveBeenCalled();
    // Et pour de bon.
    flux.arreter();
    flux.regarder(AUTO);
    expect(parti()).toEqual([{ t: "arreter" }, { ...REGARDER, codecs: ["jpeg"] }]);
  });

  it("un JPEG qui ne se lit pas non plus se signale", async () => {
    h264 = false;
    refaire();
    flux.regarder(AUTO);
    await passer(0);
    expect(parti()).toEqual([{ ...REGARDER, codecs: ["jpeg"] }]);
    lisible = false;
    for (let i = 0; i < ERREURS_MAX; i++) await recevoir(jpeg(i));
    expect(parti()).toEqual([{ t: "cle" }]);
    expect(suites.surErreur).toHaveBeenCalledExactlyOnceWith({ code: "decodage" });
  });
});

describe("les accusés", () => {
  it("partent toutes les 250 ms tant que des images arrivent", async () => {
    await ouvrir();
    await passer(10_000);
    expect(parti()).toEqual([]);
    await recevoir(jpeg(1));
    await passer(100);
    await recevoir(jpeg(2, { octets: [1, 2, 3, 4, 5] }));
    await passer(RECU_MS - 101);
    expect(parti()).toEqual([]);
    await passer(1);
    // `ms` compte depuis qu'on regarde, faute d'accusé d'avant.
    expect(parti()).toEqual([{ t: "recu", numero: 2, octets: 2 * EN_TETE + 7, ms: 10_000 + RECU_MS }]);
    await recevoir(jpeg(3));
    await passer(RECU_MS);
    expect(parti()).toEqual([{ t: "recu", numero: 3, octets: EN_TETE + 2, ms: RECU_MS }]);
    await passer(10 * RECU_MS);
    expect(parti()).toEqual([]);
    await recevoir(jpeg(4));
    await passer(RECU_MS);
    expect(parti()).toEqual([{ t: "recu", numero: 4, octets: EN_TETE + 2, ms: 11 * RECU_MS }]);
  });

  it("gardent leur rythme quand les images ne tombent pas juste", async () => {
    await ouvrir();
    for (let i = 0; i < 25; i++) {
      await recevoir(jpeg(i));
      await passer(40);
    }
    expect(parti().map((d) => d.t === "recu" && d.ms)).toEqual([RECU_MS, RECU_MS, RECU_MS, RECU_MS]);
  });

  it("une image dessinée après le dernier accusé a le sien", async () => {
    let finir: (i: ImageBitmap) => void;
    await ouvrir();
    await recevoir(jpeg(1));
    navigateur.createImageBitmap = () => new Promise((r) => (finir = r));
    await recevoir(jpeg(2));
    await passer(RECU_MS);
    expect(parti()).toMatchObject([{ t: "recu", numero: 1 }]);
    await passer(4 * RECU_MS);
    expect(parti()).toEqual([]);
    finir!({ close: vi.fn() } as never);
    await passer(RECU_MS);
    expect(parti()).toEqual([{ t: "recu", numero: 2, octets: 0, ms: 5 * RECU_MS }]);
    await passer(4 * RECU_MS);
    expect(parti()).toEqual([]);
  });

  it("des images reçues sans pouvoir se dessiner s'accusent quand même", async () => {
    await ouvrir();
    await recevoir(jpeg(1));
    await passer(10 * RECU_MS);
    parti();
    await recevoir(cleH264(2));
    await passer(RECU_MS);
    expect(parti()).toEqual([{ t: "recu", numero: 1, octets: cleH264(2).length, ms: 10 * RECU_MS }]);
  });

  it("rien tant que rien n'est dessiné, mais les octets comptent", async () => {
    await ouvrir();
    await recevoir(cleH264(1));
    await passer(RECU_MS);
    expect(parti()).toEqual([]);
    await recevoir(jpeg(2));
    await passer(RECU_MS);
    expect(parti()).toEqual([{ t: "recu", numero: 2, octets: cleH264(1).length + EN_TETE + 2, ms: 2 * RECU_MS }]);
  });

  it("repartent de zéro après un arrêt", async () => {
    await ouvrir();
    await recevoir(jpeg(1));
    await passer(100);
    flux.arreter();
    await passer(1000);
    flux.regarder(AUTO);
    await passer(1000);
    expect(parti().map((d) => d.t)).toEqual(["arreter", "regarder"]);
    await recevoir(cleH264(2));
    await passer(RECU_MS);
    expect(parti()).toEqual([]);
    await recevoir(jpeg(3));
    await passer(RECU_MS);
    expect(parti()).toEqual([{ t: "recu", numero: 3, octets: cleH264(2).length + EN_TETE + 2, ms: 1000 + 2 * RECU_MS }]);
  });

  it("changer de qualité ne les remet pas à zéro", async () => {
    await ouvrir();
    await recevoir(jpeg(1));
    await passer(100);
    flux.regarder({ mode: "manuelle", images: 5, debit: 0, nettete: 40 });
    await passer(150);
    expect(parti()).toMatchObject([{ t: "regarder" }, { t: "recu", numero: 1, ms: RECU_MS }]);
  });
});

describe("l'état et le pointeur", () => {
  it("l'état se retient et se dit", async () => {
    expect(flux.etat()).toBeNull();
    const etat = { largeur: 1280, hauteur: 800, codec: "h264", images: 30, debit: 6000 };
    await recevoir(json(3, etat));
    expect(suites.surEtat).toHaveBeenCalledExactlyOnceWith(etat);
    expect(flux.etat()).toEqual(etat);
  });

  it("le pointeur devient une adresse, celle d'avant est rendue", async () => {
    vi.mocked(URL.createObjectURL).mockReturnValueOnce("blob:a").mockReturnValueOnce("blob:b");
    await recevoir(Uint8Array.from([2, ...u16(4), ...u16(300), 0x89, 0x50]));
    expect(suites.surPointeur).toHaveBeenLastCalledWith({ x: 4, y: 300, url: "blob:a" });
    const png = vi.mocked(URL.createObjectURL).mock.calls[0][0] as Blob;
    expect([png.type, png.size]).toEqual(["image/png", 2]);
    expect(URL.revokeObjectURL).not.toHaveBeenCalled();
    suites.surPointeur.mockImplementation(() => expect(URL.revokeObjectURL).not.toHaveBeenCalled());
    await recevoir(Uint8Array.from([2, 0, 1, 0, 2, 0x89]));
    expect(suites.surPointeur).toHaveBeenLastCalledWith({ x: 1, y: 2, url: "blob:b" });
    expect(URL.revokeObjectURL).toHaveBeenCalledExactlyOnceWith("blob:a");
    suites.surPointeur.mockReset();
    // Caché.
    await recevoir(Uint8Array.from([2, 0, 0, 0, 0]));
    expect(suites.surPointeur).toHaveBeenLastCalledWith(null);
    expect(URL.revokeObjectURL).toHaveBeenLastCalledWith("blob:b");
    expect(URL.createObjectURL).toHaveBeenCalledTimes(2);
    await recevoir(Uint8Array.from([2, 0, 0, 0, 0]));
    expect(URL.revokeObjectURL).toHaveBeenCalledTimes(2);
  });

  it("sans personne pour l'entendre, rien ne casse", async () => {
    const seul = creerFlux({ transport, toile }, navigateur);
    vi.mocked(URL.createObjectURL).mockReturnValue("blob:c");
    await recevoir(json(3, { largeur: 1, hauteur: 1, codec: "jpeg", images: 1, debit: 0 }));
    await recevoir(Uint8Array.from([2, 0, 0, 0, 0, 1]));
    lisible = false;
    h264 = false;
    seul.regarder(AUTO);
    await passer(0);
    for (let i = 0; i < ERREURS_MAX; i++) await recevoir(jpeg(i));
    transport.surFermeture!();
    expect(seul.etat()).toMatchObject({ largeur: 1 });
  });
});

describe("les captures et les gestes", () => {
  it("chaque réponse retrouve sa demande", async () => {
    const zone = { x: 0, y: 0, largeur: 100, hauteur: 50 };
    const a = flux.capturer();
    const b = flux.jouer([{ action: "left_click", coordinate: [1, 2] }]);
    const c = flux.capturer(zone);
    expect(parti()).toEqual([
      { t: "capture", id: 1 },
      { t: "gestes", id: 2, gestes: [{ action: "left_click", coordinate: [1, 2] }] },
      { t: "capture", id: 3, zone },
    ]);
    await recevoir(Uint8Array.from([4, ...u32(3), 7, 8]));
    await recevoir(json(5, { id: 2 }));
    await recevoir(Uint8Array.from([4, ...u32(1), 9]));
    expect([...(await c)]).toEqual([7, 8]);
    expect(await b).toBeUndefined();
    expect([...(await a)]).toEqual([9]);
  });

  it("une erreur du bureau rejette, avec ce qu'il en dit", async () => {
    const a = flux.capturer().catch((e) => e);
    await recevoir(json(5, { id: 1, erreur: "Zone hors de l'écran." }));
    const e = await a;
    expect(e).toBeInstanceOf(ErreurHublot);
    expect(e).toMatchObject({ code: "bureau", detail: "Zone hors de l'écran.", message: "bureau" });
  });

  it("une réponse sans image à une capture est une erreur, une image pour des gestes les finit", async () => {
    const a = flux.capturer().catch((e) => e);
    await recevoir(json(5, { id: 1 }));
    expect(await a).toMatchObject({ code: "bureau", detail: undefined });
    const b = flux.jouer([]);
    await recevoir(Uint8Array.from([4, ...u32(2), 7]));
    expect(await b).toBeUndefined();
  });

  it("une réponse inconnue ou en double est ignorée", async () => {
    const a = flux.capturer();
    await recevoir(json(5, { id: 9, erreur: "perdue" }));
    await recevoir(json(5, { id: 9 }));
    await recevoir(Uint8Array.from([4, ...u32(8)]));
    await recevoir(Uint8Array.from([4, ...u32(1), 1]));
    await recevoir(json(5, { id: 1, erreur: "trop tard" }));
    expect([...(await a)]).toEqual([1]);
  });

  it("la fermeture du transport rejette tout et le dit", async () => {
    await ouvrir();
    await recevoir(jpeg(1));
    const a = flux.capturer().catch((e) => e);
    const b = flux.jouer([]).catch((e) => e);
    parti();
    transport.surFermeture!();
    expect(await a).toMatchObject({ code: "ferme" });
    expect(await b).toMatchObject({ code: "ferme" });
    expect(suites.surFermeture).toHaveBeenCalledOnce();
    await passer(RECU_MS);
    cacher(true);
    cacher(false);
    flux.regarder(AUTO);
    flux.arreter();
    flux.envoyer({ t: "cle" });
    // Plus rien ne part, pas même « arreter ».
    expect(parti()).toEqual([]);
    await expect(flux.capturer()).rejects.toMatchObject({ code: "ferme" });
    await expect(flux.jouer([])).rejects.toMatchObject({ code: "ferme" });
  });
});

describe("fermer", () => {
  it("dit l'arrêt, rejette, rend l'adresse du pointeur et lâche le transport", async () => {
    await ouvrir();
    vi.mocked(URL.createObjectURL).mockReturnValue("blob:a");
    await recevoir(Uint8Array.from([2, 0, 1, 0, 2, 0x89]));
    await recevoir(jpeg(1));
    const a = flux.capturer().catch((e) => e);
    parti();
    flux.fermer();
    flux.fermer();
    expect(parti()).toEqual([{ t: "arreter" }]);
    expect(await a).toMatchObject({ code: "ferme" });
    expect(URL.revokeObjectURL).toHaveBeenCalledExactlyOnceWith("blob:a");
    expect(transport.surMessage).toBeNull();
    expect(transport.surFermeture).toBeNull();
    expect(suites.surFermeture).not.toHaveBeenCalled();
    await passer(RECU_MS);
    expect(vi.getTimerCount()).toBe(0);
    cacher(false);
    expect(parti()).toEqual([]);
  });

  it("avant même de connaître les codecs, rien ne part", async () => {
    refaire();
    flux.regarder(AUTO);
    flux.fermer();
    await passer(0);
    expect(parti()).toEqual([]);
  });

  it("une seconde fois, ne touche pas au flux suivant ni au pointeur", () => {
    flux.fermer();
    expect(URL.revokeObjectURL).not.toHaveBeenCalled();
    const suivant = creerFlux({ transport, toile }, navigateur);
    flux.fermer();
    expect(transport.surMessage).not.toBeNull();
    suivant.fermer();
  });

  it("n'écoute plus la page", () => {
    const retirer = vi.spyOn(document, "removeEventListener");
    flux.fermer();
    expect(retirer).toHaveBeenCalledWith("visibilitychange", expect.any(Function));
  });
});

it("envoyer transmet la demande telle quelle", () => {
  flux.envoyer({ t: "taille", largeur: 1280, hauteur: 800 });
  expect(parti()).toEqual([{ t: "taille", largeur: 1280, hauteur: 800 }]);
});
