// Décoder les images du bureau de Hublot (docs/hublot.md, § 2) : H.264 par
// WebCodecs, là où le navigateur l'a, et JPEG par bandes partout. Les images se
// dessinent dans l'ordre où elles sont arrivées, et chacune est fermée : une
// image gardée tient de la mémoire vidéo.

import type { Codec, ImageRecue } from "./messages";

/** Ce qu'il faut du navigateur ; `VideoDecoder` manque à Firefox sur Android. */
export interface NavigateurVideo {
  VideoDecoder?: typeof VideoDecoder;
  EncodedVideoChunk?: typeof EncodedVideoChunk;
  createImageBitmap(image: Blob): Promise<ImageBitmap>;
  maintenant(): number;
}

export interface SuitesDecodeur {
  /** L'image n'est à lire que pendant l'appel. */
  dessiner(image: CanvasImageSource, place: ImageRecue): void;
  dessinee(numero: number): void;
  demanderCle(): void;
  /** Trop d'erreurs : ce codec ne se lit pas ici. */
  renoncer(codec: Codec): void;
}

/** Au plus d'images en cours de décodage : une seconde. */
export const FILE_MAX = 30;
/** Ce nombre d'erreurs en `FENETRE_MS` fait renoncer. */
export const ERREURS_MAX = 3;
const FENETRE_MS = 10_000;
/** Une image clé qui n'est pas venue se redemande après ce temps. */
export const RAPPEL_CLE_MS = 1000;
/** Ce qu'encode le bureau (profil de base contraint, niveau 5.0). */
const CODEC_DU_BUREAU = "avc1.42c032";
const NAL_SPS = 7;

const vraiNavigateur = (): NavigateurVideo => ({
  VideoDecoder: globalThis.VideoDecoder,
  EncodedVideoChunk: globalThis.EncodedVideoChunk,
  createImageBitmap: (b) => createImageBitmap(b),
  maintenant: () => performance.now(),
});

const configuration = (codec: string): VideoDecoderConfig => ({ codec, optimizeForLatency: true });

/** Les codecs que lit ce navigateur, le préféré d'abord. */
export async function codecsLus({ VideoDecoder }: NavigateurVideo = vraiNavigateur()): Promise<Codec[]> {
  try {
    // Sans `VideoDecoder`, la question échoue : il ne lit pas le H.264.
    const lu = await VideoDecoder!.isConfigSupported(configuration(CODEC_DU_BUREAU));
    return lu.supported ? ["h264", "jpeg"] : ["jpeg"];
  } catch {
    return ["jpeg"];
  }
}

/** Le nom du codec d'après le SPS (profil, contraintes, niveau) d'un flux Annex B. */
export function codecDuSps(o: Uint8Array): string | null {
  for (let i = 0; i + 6 < o.length; i++) {
    if (o[i] !== 0 || o[i + 1] !== 0 || o[i + 2] !== 1 || (o[i + 3] & 31) !== NAL_SPS) continue;
    return `avc1.${[...o.subarray(i + 4, i + 7)].map((x) => x.toString(16).padStart(2, "0")).join("")}`;
  }
  return null;
}

export function creerDecodeur(suites: SuitesDecodeur, navigateur?: NavigateurVideo) {
  const nav = () => navigateur ?? vraiNavigateur();
  const maintenant = () => nav().maintenant();
  let video: { decodeur: VideoDecoder; config?: string; enCours: Map<number, ImageRecue> } | null = null;
  /** Les bandes JPEG en cours ; une autre liste quand on les abandonne. */
  let bandes = new Set<ImageRecue>();
  /** La dernière bande JPEG, une fois dessinée. */
  let suite = Promise.resolve();
  let jpegReclame = false;
  let h264Perdu = false;
  let horodatage = 0;
  let cleDemandee = maintenant();
  // Stryker disable next-line ArrayDeclaration: ce qui n'est pas une heure sort de la fenêtre au premier calcul.
  let erreurs: number[] = [];

  const reclamer = () => {
    cleDemandee = maintenant();
    suites.demanderCle();
  };
  const fermerVideo = () => {
    // Après une erreur, le navigateur a déjà fermé le décodeur.
    if (video && video.decodeur.state !== "closed") video.decodeur.close();
    video = null;
  };
  /** Compte une erreur ; vrai s'il y en a trop. */
  const trop = () => {
    const t = maintenant();
    erreurs = [...erreurs.filter((e) => t - e < FENETRE_MS), t];
    if (erreurs.length < ERREURS_MAX) return false;
    // Stryker disable next-line ArrayDeclaration: de même.
    erreurs = [];
    return true;
  };
  const erreurVideo = () => {
    fermerVideo();
    if (trop()) {
      h264Perdu = true;
      suites.renoncer("h264");
    } else reclamer();
  };
  const montrer = (image: ImageBitmap | VideoFrame, place: ImageRecue) => {
    try {
      suites.dessiner(image, place);
    } finally {
      image.close();
    }
    suites.dessinee(place.numero);
  };

  const ouvrirVideo = () => {
    const enCours = new Map<number, ImageRecue>();
    const decodeur: VideoDecoder = new (nav().VideoDecoder!)({
      output(image) {
        const place = enCours.get(image.timestamp);
        if (video?.decodeur !== decodeur || !place) return image.close();
        // Celles d'avant, s'il en reste, le navigateur les a sautées.
        for (const t of enCours.keys()) if (t <= image.timestamp) enCours.delete(t);
        montrer(image, place);
      },
      error() {
        if (video?.decodeur === decodeur) erreurVideo();
      },
    });
    return { decodeur, enCours };
  };

  const recevoirVideo = (image: ImageRecue) => {
    if (h264Perdu) return;
    if (video && video.enCours.size >= FILE_MAX) {
      fermerVideo();
      if (!image.cle) return reclamer();
    }
    const codec = image.cle ? codecDuSps(image.octets) : null;
    if (!video && !codec) {
      if (maintenant() - cleDemandee >= RAPPEL_CLE_MS) reclamer();
      return;
    }
    try {
      video ??= ouvrirVideo();
      if (codec) {
        // Une image clé couvre tout : les bandes en route n'ont plus à se dessiner.
        bandes = new Set();
        const config = `${codec} ${image.largeur}x${image.hauteur}`;
        if (video.config !== config) video.decodeur.configure(configuration(codec));
        video.config = config;
      }
      const timestamp = ++horodatage;
      const morceau = { type: image.cle ? "key" : "delta", timestamp, data: image.octets } as const;
      video.decodeur.decode(new (nav().EncodedVideoChunk!)(morceau));
      video.enCours.set(timestamp, image);
    } catch {
      erreurVideo();
    }
  };

  const erreurJpeg = () => {
    if (trop()) suites.renoncer("jpeg");
    else if (!jpegReclame) reclamer();
    jpegReclame = true;
  };
  const recevoirJpeg = (image: ImageRecue) => {
    fermerVideo();
    if (bandes.size >= FILE_MAX) {
      bandes = new Set();
      reclamer();
    }
    const miennes = bandes.add(image);
    const lue = nav().createImageBitmap(new Blob([image.octets], { type: "image/jpeg" }));
    const avant = suite;
    suite = (async () => {
      const bande = await lue.catch(() => {});
      await avant;
      miennes.delete(image);
      const abandonnee = miennes !== bandes;
      if (!bande) return abandonnee ? undefined : erreurJpeg();
      if (abandonnee) return bande.close();
      jpegReclame = false;
      montrer(bande, image);
    })().catch(() => {
      // Le dessin a échoué ; la bande est fermée, la suivante se dessinera.
    });
  };

  return {
    recevoir(image: ImageRecue) {
      if (image.codec === "h264") recevoirVideo(image);
      else recevoirJpeg(image);
    },
    /** Oublie tout ce qui est en route ; la suite repart d'une image clé. */
    vider() {
      fermerVideo();
      bandes = new Set();
      cleDemandee = maintenant();
    },
  };
}
