import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  ERREURS_MAX,
  FILE_MAX,
  type NavigateurVideo,
  RAPPEL_CLE_MS,
  codecDuSps,
  codecsLus,
  creerDecodeur,
} from "./decodeur";
import type { ImageRecue } from "./messages";

/** Une unité NAL précédée de son code de départ. */
const nal = (...o: number[]) => [0, 0, 0, 1, ...o];
const SPS = nal(0x67, 0x42, 0xc0, 0x32, 0x89);
const CLE = [...SPS, ...nal(0x68, 0xce), ...nal(0x65, 1, 2)];
const SUITE = nal(0x41, 0x9a);

let numero = 0;
const h264 = (cle: boolean, plus: Partial<ImageRecue> = {}): ImageRecue => ({
  sorte: "image",
  codec: "h264",
  cle,
  numero: ++numero,
  largeur: 1280,
  hauteur: 800,
  haut: 0,
  bande: 800,
  octets: Uint8Array.from(cle ? CLE : SUITE),
  ...plus,
});
const jpeg = (haut: number, plus: Partial<ImageRecue> = {}) =>
  h264(false, { codec: "jpeg", haut, bande: 64, octets: Uint8Array.from([0xff, 0xd8, haut]), ...plus });

class FauxDecodeur {
  static tous: FauxDecodeur[] = [];
  state = "unconfigured";
  configs: VideoDecoderConfig[] = [];
  morceaux: { type: string; timestamp: number; data: Uint8Array }[] = [];
  jette = false;
  constructor(readonly suites: VideoDecoderInit) {
    FauxDecodeur.tous.push(this);
  }
  configure(c: VideoDecoderConfig) {
    this.state = "configured";
    this.configs.push(c);
  }
  decode(m: EncodedVideoChunk) {
    if (this.jette) throw new TypeError("morceau refusé");
    this.morceaux.push(m as never);
  }
  close() {
    if (this.state === "closed") throw new DOMException("déjà fermé", "InvalidStateError");
    this.state = "closed";
  }
  /** Le navigateur rend l'image du morceau `i`. */
  rendre(i: number) {
    const image = { timestamp: this.morceaux[i].timestamp, close: vi.fn() };
    this.suites.output(image as never);
    return image;
  }
  /** Le navigateur échoue : il a déjà fermé le décodeur. */
  echouer() {
    this.state = "closed";
    this.suites.error(new DOMException("illisible", "EncodingError"));
  }
}

/** Les JPEG en cours de décodage. */
let bitmaps: { blob: Blob; rendre(): { close: ReturnType<typeof vi.fn> }; echouer(): void }[];
let t: number;
let navigateur: NavigateurVideo;
const suites = { dessiner: vi.fn(), dessinee: vi.fn(), demanderCle: vi.fn(), renoncer: vi.fn() };
let d: ReturnType<typeof creerDecodeur>;

const attendre = () => new Promise((r) => setTimeout(r));
const dernier = () => FauxDecodeur.tous[FauxDecodeur.tous.length - 1];

beforeEach(() => {
  vi.resetAllMocks();
  FauxDecodeur.tous = [];
  bitmaps = [];
  t = 1000;
  numero = 0;
  navigateur = {
    VideoDecoder: FauxDecodeur as never,
    EncodedVideoChunk: class {
      constructor(init: object) {
        Object.assign(this, init);
      }
    } as never,
    createImageBitmap: (blob) =>
      new Promise((oui, non) => {
        const image = { close: vi.fn() };
        bitmaps.push({ blob, rendre: () => (oui(image as never), image), echouer: () => non(new Error("illisible")) });
      }),
    maintenant: () => t,
  };
  d = creerDecodeur(suites, navigateur);
});

describe("codecDuSps", () => {
  it("lit profil, contraintes et niveau, même petits", () => {
    expect(codecDuSps(Uint8Array.from(CLE))).toBe("avc1.42c032");
    expect(codecDuSps(Uint8Array.from([0, 0, 1, 0x27, 0x4d, 0, 0x0a]))).toBe("avc1.4d000a");
  });

  it("le trouve derrière une autre unité", () => {
    expect(codecDuSps(Uint8Array.from([...nal(0x09, 0xf0), ...SPS]))).toBe("avc1.42c032");
  });

  it("ne trouve rien sans SPS entier ni code de départ", () => {
    expect(codecDuSps(Uint8Array.from(SUITE))).toBeNull();
    expect(codecDuSps(Uint8Array.from([]))).toBeNull();
    expect(codecDuSps(Uint8Array.from([0, 0, 1, 0x67, 0x42, 0xc0]))).toBeNull();
    for (const faux of [[1, 0, 1], [0, 1, 1], [0, 0, 2]]) expect(codecDuSps(Uint8Array.from([...faux, 0x67, 1, 2, 3]))).toBeNull();
  });
});

describe("codecsLus", () => {
  const avec = (isConfigSupported: unknown) => ({ ...navigateur, VideoDecoder: { isConfigSupported } as never });

  it("sans VideoDecoder, le JPEG seul", async () => {
    expect(await codecsLus({ ...navigateur, VideoDecoder: undefined })).toEqual(["jpeg"]);
  });

  it("H.264 d'abord quand il se lit", async () => {
    const demande = vi.fn(async () => ({ supported: true }));
    expect(await codecsLus(avec(demande))).toEqual(["h264", "jpeg"]);
    expect(demande).toHaveBeenCalledWith({ codec: "avc1.42c032", optimizeForLatency: true });
  });

  it("le JPEG seul s'il ne se lit pas, ou si la question échoue", async () => {
    expect(await codecsLus(avec(async () => ({ supported: false })))).toEqual(["jpeg"]);
    expect(await codecsLus(avec(async () => Promise.reject(new TypeError("inconnu"))))).toEqual(["jpeg"]);
  });
});

describe("H.264", () => {
  it("configure sur l'image clé, sans description, puis décode dans l'ordre", () => {
    d.recevoir(h264(true));
    d.recevoir(h264(false));
    expect(FauxDecodeur.tous).toHaveLength(1);
    expect(dernier().configs).toEqual([{ codec: "avc1.42c032", optimizeForLatency: true }]);
    const [a, b] = dernier().morceaux;
    expect([a.type, b.type]).toEqual(["key", "delta"]);
    expect(b.timestamp).toBeGreaterThan(a.timestamp);
    expect(a.data).toEqual(Uint8Array.from(CLE));
  });

  it("dessine l'image à sa place, puis la ferme et le dit", () => {
    const image = h264(true);
    d.recevoir(image);
    const rendue = dernier().rendre(0);
    expect(suites.dessiner).toHaveBeenCalledExactlyOnceWith(rendue, image);
    expect(suites.dessinee).toHaveBeenCalledExactlyOnceWith(1);
    expect(rendue.close).toHaveBeenCalledOnce();
    expect(suites.dessiner.mock.invocationCallOrder[0]).toBeLessThan(rendue.close.mock.invocationCallOrder[0]);
  });

  it("ferme l'image même si le dessin échoue", () => {
    d.recevoir(h264(true));
    suites.dessiner.mockImplementation(() => {
      throw new Error("toile perdue");
    });
    const image = { timestamp: dernier().morceaux[0].timestamp, close: vi.fn() };
    expect(() => dernier().suites.output(image as never)).toThrow("toile perdue");
    expect(image.close).toHaveBeenCalledOnce();
  });

  it("jette ce qui précède la première clé, et la redemande si elle tarde", () => {
    d.recevoir(h264(false));
    expect(FauxDecodeur.tous).toHaveLength(0);
    expect(suites.demanderCle).not.toHaveBeenCalled();
    t += RAPPEL_CLE_MS - 1;
    d.recevoir(h264(false));
    expect(suites.demanderCle).not.toHaveBeenCalled();
    t += 1;
    d.recevoir(h264(false));
    d.recevoir(h264(false));
    expect(suites.demanderCle).toHaveBeenCalledOnce();
    d.recevoir(h264(true));
    expect(dernier().morceaux).toHaveLength(1);
  });

  it("une image clé sans SPS ne peut pas commencer", () => {
    const sansSps = h264(true, { octets: Uint8Array.from(nal(0x65, 1)) });
    d.recevoir(sansSps);
    expect(FauxDecodeur.tous).toHaveLength(0);
    t += RAPPEL_CLE_MS;
    d.recevoir(sansSps);
    expect(suites.demanderCle).toHaveBeenCalledOnce();
  });

  it("une image clé sans SPS suit la configuration en place", () => {
    d.recevoir(h264(true));
    d.recevoir(h264(true, { octets: Uint8Array.from(nal(0x65, 1)) }));
    expect(dernier().configs).toHaveLength(1);
    expect(dernier().morceaux.map((m) => m.type)).toEqual(["key", "key"]);
  });

  it("reconfigure quand la taille ou le profil change, et seulement là", () => {
    d.recevoir(h264(true));
    d.recevoir(h264(true));
    expect(dernier().configs).toHaveLength(1);
    d.recevoir(h264(true, { largeur: 1920 }));
    expect(dernier().configs).toHaveLength(2);
    d.recevoir(h264(true, { largeur: 1920, hauteur: 1080 }));
    expect(dernier().configs).toHaveLength(3);
    const autre = Uint8Array.from(CLE);
    autre[7] = 0x1f;
    d.recevoir(h264(true, { largeur: 1920, hauteur: 1080, octets: autre }));
    expect(dernier().configs[3].codec).toBe("avc1.42c01f");
    expect(dernier().morceaux).toHaveLength(5);
    expect(FauxDecodeur.tous).toHaveLength(1);
  });

  it("chaque image rendue retrouve sa taille, même après un changement", () => {
    d.recevoir(h264(true));
    d.recevoir(h264(true, { largeur: 1920 }));
    dernier().rendre(0);
    dernier().rendre(1);
    expect(suites.dessiner.mock.calls.map(([, i]) => i.largeur)).toEqual([1280, 1920]);
  });

  it("une erreur demande une clé et repart d'elle, avec un décodeur neuf", () => {
    d.recevoir(h264(true));
    d.recevoir(h264(false));
    const casse = dernier();
    casse.echouer();
    // Une erreur redite après coup ne compte pas.
    casse.echouer();
    expect(suites.demanderCle).toHaveBeenCalledOnce();
    d.recevoir(h264(false));
    expect(FauxDecodeur.tous).toHaveLength(1);
    // La clé vient d'être demandée : pas deux fois.
    expect(suites.demanderCle).toHaveBeenCalledOnce();
    d.recevoir(h264(true));
    expect(FauxDecodeur.tous).toHaveLength(2);
    expect(dernier().morceaux).toHaveLength(1);
    // Ce que rend encore l'ancien se ferme sans se dessiner, et ses erreurs ne comptent plus.
    expect(casse.rendre(1).close).toHaveBeenCalledOnce();
    expect(suites.dessiner).not.toHaveBeenCalled();
    casse.echouer();
    expect(suites.demanderCle).toHaveBeenCalledOnce();
  });

  it("un refus immédiat du navigateur compte comme une erreur", () => {
    d.recevoir(h264(true));
    const casse = dernier();
    casse.jette = true;
    d.recevoir(h264(false));
    expect(casse.state).toBe("closed");
    expect(suites.demanderCle).toHaveBeenCalledOnce();
  });

  it("des erreurs répétées font renoncer au H.264", () => {
    t = 100_000;
    for (let i = 0; i < ERREURS_MAX; i++) {
      expect(suites.renoncer).not.toHaveBeenCalled();
      d.recevoir(h264(true));
      dernier().echouer();
      t += 1000;
    }
    expect(suites.renoncer).toHaveBeenCalledExactlyOnceWith("h264");
    expect(suites.demanderCle).toHaveBeenCalledTimes(ERREURS_MAX - 1);
    // Une image H.264 encore en route ne relance rien.
    d.recevoir(h264(true));
    d.recevoir(h264(false));
    expect(FauxDecodeur.tous).toHaveLength(ERREURS_MAX);
    expect(suites.demanderCle).toHaveBeenCalledTimes(ERREURS_MAX - 1);
  });

  it("des erreurs éloignées ne font pas renoncer", () => {
    for (let i = 0; i < ERREURS_MAX + 2; i++) {
      d.recevoir(h264(true));
      dernier().echouer();
      t += 5000;
    }
    expect(suites.renoncer).not.toHaveBeenCalled();
    expect(suites.demanderCle).toHaveBeenCalledTimes(ERREURS_MAX + 2);
  });

  it("une file qui déborde se vide et redemande une clé", () => {
    d.recevoir(h264(true));
    for (let i = 1; i < FILE_MAX; i++) d.recevoir(h264(false));
    expect(dernier().morceaux).toHaveLength(FILE_MAX);
    expect(suites.demanderCle).not.toHaveBeenCalled();
    d.recevoir(h264(false));
    expect(dernier().morceaux).toHaveLength(FILE_MAX);
    expect(dernier().state).toBe("closed");
    expect(suites.demanderCle).toHaveBeenCalledOnce();
    // Ce n'est pas une erreur de décodage.
    d.recevoir(h264(true));
    expect(FauxDecodeur.tous).toHaveLength(2);
    expect(dernier().morceaux).toHaveLength(1);
  });

  it("une clé qui arrive sur une file pleine suffit à repartir", () => {
    d.recevoir(h264(true));
    for (let i = 1; i < FILE_MAX; i++) d.recevoir(h264(false));
    d.recevoir(h264(true));
    expect(FauxDecodeur.tous).toHaveLength(2);
    expect(dernier().morceaux).toHaveLength(1);
    expect(suites.demanderCle).not.toHaveBeenCalled();
  });

  it("une image rendue libère la file, avec celles que le navigateur a sautées", () => {
    d.recevoir(h264(true));
    for (let i = 1; i < FILE_MAX; i++) d.recevoir(h264(false));
    dernier().rendre(FILE_MAX - 1);
    for (let i = 0; i < FILE_MAX; i++) d.recevoir(h264(false));
    expect(suites.demanderCle).not.toHaveBeenCalled();
    d.recevoir(h264(false));
    expect(suites.demanderCle).toHaveBeenCalledOnce();
  });

  it("une image rendue ne libère pas celles qui la suivent", () => {
    d.recevoir(h264(true));
    for (let i = 1; i < FILE_MAX; i++) d.recevoir(h264(false));
    dernier().rendre(0);
    d.recevoir(h264(false));
    expect(suites.demanderCle).not.toHaveBeenCalled();
    d.recevoir(h264(false));
    expect(suites.demanderCle).toHaveBeenCalledOnce();
  });

  it("vider ferme le décodeur et attend une nouvelle clé", () => {
    d.recevoir(h264(true));
    const ancien = dernier();
    d.vider();
    d.vider();
    expect(ancien.state).toBe("closed");
    expect(ancien.rendre(0).close).toHaveBeenCalledOnce();
    expect(suites.dessiner).not.toHaveBeenCalled();
    t += RAPPEL_CLE_MS;
    d.vider();
    d.recevoir(h264(false));
    expect(FauxDecodeur.tous).toHaveLength(1);
    expect(suites.demanderCle).not.toHaveBeenCalled();
    d.recevoir(h264(true));
    expect(FauxDecodeur.tous).toHaveLength(2);
  });
});

describe("JPEG", () => {
  it("décode en parallèle, dessine dans l'ordre et ferme chaque bande", async () => {
    const [a, b] = [jpeg(0), jpeg(64)];
    d.recevoir(a);
    d.recevoir(b);
    expect(bitmaps).toHaveLength(2);
    expect(bitmaps[0].blob.type).toBe("image/jpeg");
    expect(bitmaps[0].blob.size).toBe(3);
    const seconde = bitmaps[1].rendre();
    await attendre();
    expect(suites.dessiner).not.toHaveBeenCalled();
    const premiere = bitmaps[0].rendre();
    await attendre();
    expect(suites.dessiner.mock.calls).toEqual([[premiere, a], [seconde, b]]);
    expect(suites.dessinee.mock.calls).toEqual([[1], [2]]);
    expect(premiere.close).toHaveBeenCalledOnce();
    expect(seconde.close).toHaveBeenCalledOnce();
  });

  it("une bande illisible demande une clé, une seule fois, et laisse passer les autres", async () => {
    d.recevoir(jpeg(0));
    d.recevoir(jpeg(64));
    d.recevoir(jpeg(128));
    bitmaps[0].echouer();
    bitmaps[1].echouer();
    bitmaps[2].rendre();
    await attendre();
    expect(suites.demanderCle).toHaveBeenCalledOnce();
    expect(suites.dessinee.mock.calls).toEqual([[3]]);
    // Une erreur après une bande lue redemande.
    d.recevoir(jpeg(0));
    bitmaps[3].echouer();
    await attendre();
    expect(suites.demanderCle).toHaveBeenCalledTimes(1);
    expect(suites.renoncer).toHaveBeenCalledExactlyOnceWith("jpeg");
  });

  it("redemande une clé pour une erreur qui suit une bande lue", async () => {
    for (const _ of [1, 2]) {
      d.recevoir(jpeg(0));
      bitmaps[bitmaps.length - 1].echouer();
      await attendre();
      d.recevoir(jpeg(0));
      bitmaps[bitmaps.length - 1].rendre();
      await attendre();
    }
    expect(suites.demanderCle).toHaveBeenCalledTimes(2);
  });

  it("un dessin qui échoue ferme quand même la bande et n'arrête pas la suite", async () => {
    suites.dessiner.mockImplementationOnce(() => {
      throw new Error("toile perdue");
    });
    d.recevoir(jpeg(0));
    d.recevoir(jpeg(64));
    const [a, b] = bitmaps.map((x) => x.rendre());
    await attendre();
    expect(a.close).toHaveBeenCalledOnce();
    expect(b.close).toHaveBeenCalledOnce();
    expect(suites.dessinee.mock.calls).toEqual([[2]]);
  });

  it("une file qui déborde se vide et redemande tout", async () => {
    for (let i = 0; i < FILE_MAX; i++) d.recevoir(jpeg(i));
    expect(suites.demanderCle).not.toHaveBeenCalled();
    d.recevoir(jpeg(64));
    expect(suites.demanderCle).toHaveBeenCalledOnce();
    expect(bitmaps).toHaveLength(FILE_MAX + 1);
    const images = bitmaps.map((b) => b.rendre());
    await attendre();
    // Seule la dernière, qui a trouvé la file vide, se dessine ; toutes se ferment.
    expect(suites.dessinee.mock.calls).toEqual([[FILE_MAX + 1]]);
    for (const i of images) expect(i.close).toHaveBeenCalledOnce();
  });

  it("une bande finie, lue ou non, libère sa place", async () => {
    for (let i = 0; i < 2 * FILE_MAX; i++) {
      d.recevoir(jpeg(0));
      bitmaps[i].rendre();
      await attendre();
    }
    expect(suites.demanderCle).not.toHaveBeenCalled();
    d.recevoir(jpeg(0));
    bitmaps[2 * FILE_MAX].echouer();
    await attendre();
    suites.demanderCle.mockClear();
    for (let i = 0; i < FILE_MAX; i++) d.recevoir(jpeg(0));
    expect(suites.demanderCle).not.toHaveBeenCalled();
  });

  it("vider ferme sans dessiner ce qui se décodait, et tait ses erreurs", async () => {
    d.recevoir(jpeg(0));
    d.recevoir(jpeg(64));
    d.vider();
    const image = bitmaps[0].rendre();
    bitmaps[1].echouer();
    await attendre();
    expect(image.close).toHaveBeenCalledOnce();
    expect(suites.dessiner).not.toHaveBeenCalled();
    expect(suites.demanderCle).not.toHaveBeenCalled();
  });
});

describe("d'un codec à l'autre", () => {
  it("le JPEG ferme le décodeur H.264, dont rien ne se dessine plus", async () => {
    d.recevoir(h264(true));
    const video = dernier();
    d.recevoir(jpeg(0));
    expect(video.state).toBe("closed");
    video.rendre(0);
    expect(suites.dessiner).not.toHaveBeenCalled();
    bitmaps[0].rendre();
    await attendre();
    expect(suites.dessinee.mock.calls).toEqual([[2]]);
  });

  it("une clé H.264 remplace les bandes en route ; une image non clé, non", async () => {
    d.recevoir(jpeg(0));
    d.recevoir(h264(false));
    bitmaps[0].rendre();
    await attendre();
    expect(suites.dessinee.mock.calls).toEqual([[1]]);
    d.recevoir(jpeg(0));
    d.recevoir(h264(true));
    expect(bitmaps[1].rendre()).toBeDefined();
    await attendre();
    expect(suites.dessinee.mock.calls).toEqual([[1]]);
    dernier().rendre(0);
    expect(suites.dessinee.mock.calls).toEqual([[1], [4]]);
  });

  it("les erreurs du H.264 ne condamnent pas le JPEG", async () => {
    for (let i = 0; i < ERREURS_MAX; i++) {
      d.recevoir(h264(true));
      dernier().echouer();
    }
    d.recevoir(jpeg(0));
    bitmaps[0].echouer();
    await attendre();
    expect(suites.renoncer.mock.calls).toEqual([["h264"]]);
  });
});

describe("le vrai navigateur", () => {
  it("prend ses API sur la page, au moment de s'en servir", async () => {
    // jsdom n'a ni VideoDecoder ni createImageBitmap.
    expect(await codecsLus()).toEqual(["jpeg"]);
    const vrai = creerDecodeur(suites);
    vi.stubGlobal("createImageBitmap", vi.fn(async () => ({ close: vi.fn() })));
    vrai.recevoir(jpeg(0));
    await attendre();
    expect(suites.dessinee).toHaveBeenCalledOnce();
    vi.stubGlobal("VideoDecoder", FauxDecodeur);
    vi.stubGlobal("EncodedVideoChunk", navigateur.EncodedVideoChunk);
    vrai.recevoir(h264(false));
    vrai.recevoir(h264(true));
    expect(dernier().morceaux).toHaveLength(1);
    expect(suites.demanderCle).not.toHaveBeenCalled();
    vrai.vider();
    vi.spyOn(performance, "now").mockReturnValue(performance.now() + RAPPEL_CLE_MS);
    vrai.recevoir(h264(false));
    expect(suites.demanderCle).toHaveBeenCalledOnce();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });
});
