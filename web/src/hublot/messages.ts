// Les messages entre la page et le bureau de Hublot (docs/hublot.md, § 2).
// Le bureau n'est pas digne de confiance : ce qui est mal formé donne `null`.

export type Codec = "h264" | "jpeg";
export type Bouton = "gauche" | "milieu" | "droit";

export interface ImageRecue {
  sorte: "image";
  codec: Codec;
  cle: boolean;
  numero: number;
  /** L'écran entier. */
  largeur: number;
  hauteur: number;
  /** La bande que l'image remplit. */
  haut: number;
  bande: number;
  octets: Uint8Array<ArrayBuffer>;
}
export interface Etat {
  largeur: number;
  hauteur: number;
  codec: Codec;
  images: number;
  /** En kbit/s ; 0 : sans plafond. */
  debit: number;
}
export type MessageDuBureau =
  | ImageRecue
  /** `x`, `y` : le point actif ; `png` vide : pointeur caché. */
  | { sorte: "pointeur"; x: number; y: number; png: Uint8Array<ArrayBuffer> }
  | ({ sorte: "etat" } & Etat)
  | { sorte: "capture"; id: number; png: Uint8Array<ArrayBuffer> }
  | { sorte: "reponse"; id: number; erreur?: string };

export type Qualite = { mode: "auto" } | { mode: "manuelle"; images: number; debit: number; nettete: number };
export interface Zone {
  x: number;
  y: number;
  largeur: number;
  hauteur: number;
}
/** Un geste d'agent (docs/hublot.md, § 4) ; le bureau vérifie ses champs. */
export type Geste = { action: string } & Record<string, unknown>;

export type Demande =
  | { t: "regarder"; codecs: Codec[]; qualite: Qualite }
  | { t: "arreter" }
  | { t: "cle" }
  | { t: "recu"; numero: number; octets: number; ms: number }
  | { t: "taille"; largeur: number; hauteur: number }
  | { t: "souris"; x: number; y: number }
  | { t: "bouton"; bouton: Bouton; bas: boolean }
  | { t: "molette"; dx: number; dy: number }
  | { t: "touche"; code: string; bas: boolean }
  | { t: "texte"; texte: string }
  | { t: "gestes"; id: number; gestes: Geste[] }
  | { t: "capture"; id: number; zone?: Zone };

/** Le plus grand écran d'un bureau. */
const LARGEUR_MAX = 3840;
const HAUTEUR_MAX = 2160;
const EN_TETE_IMAGE = 15;
const EN_TETE_COURT = 5;
const DEMANDE = 16;

const nombre = (v: unknown): v is number => typeof v === "number" && v >= 0;
/** `>>>` rend un `u32` tel quel, et lui seul. */
const estU32 = (v: unknown): v is number => (v as number) >>> 0 === v;
const estCodec = (v: unknown): v is Codec => v === "h264" || v === "jpeg";

function lireImage(o: Uint8Array<ArrayBuffer>, v: DataView): ImageRecue | null {
  if (o.length < EN_TETE_IMAGE) return null;
  const codec = ([undefined, "h264", "jpeg"] as const)[o[1]];
  const [largeur, hauteur, haut, bande] = [7, 9, 11, 13].map((i) => v.getUint16(i));
  if (!codec || largeur === 0 || largeur > LARGEUR_MAX || hauteur > HAUTEUR_MAX) return null;
  if (bande === 0 || haut + bande > hauteur) return null;
  const octets = o.subarray(EN_TETE_IMAGE);
  return { sorte: "image", codec, cle: (o[2] & 1) === 1, numero: v.getUint32(3), largeur, hauteur, haut, bande, octets };
}

/** Le JSON d'un message, ses champs à vérifier ; illisible, il n'en a aucun. */
function lireObjet(o: Uint8Array): Record<string, unknown> {
  try {
    return JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(o.subarray(1))) ?? {};
  } catch {
    return {};
  }
}

function lireEtat(o: Uint8Array): MessageDuBureau | null {
  const { largeur, hauteur, codec, images, debit } = lireObjet(o);
  if (!nombre(largeur) || !nombre(hauteur) || !estCodec(codec) || !nombre(images) || !nombre(debit)) return null;
  return { sorte: "etat", largeur, hauteur, codec, images, debit };
}

function lireReponse(o: Uint8Array): MessageDuBureau | null {
  const { id, erreur } = lireObjet(o);
  if (!estU32(id)) return null;
  if (erreur == null) return { sorte: "reponse", id };
  return typeof erreur === "string" ? { sorte: "reponse", id, erreur } : null;
}

export function lireMessage(o: Uint8Array<ArrayBuffer>): MessageDuBureau | null {
  const v = new DataView(o.buffer, o.byteOffset, o.byteLength);
  switch (o[0]) {
    case 1:
      return lireImage(o, v);
    case 2:
      if (o.length < EN_TETE_COURT) return null;
      return { sorte: "pointeur", x: v.getUint16(1), y: v.getUint16(3), png: o.subarray(EN_TETE_COURT) };
    case 3:
      return lireEtat(o);
    case 4:
      if (o.length < EN_TETE_COURT) return null;
      return { sorte: "capture", id: v.getUint32(1), png: o.subarray(EN_TETE_COURT) };
    case 5:
      return lireReponse(o);
    default:
      return null;
  }
}

export function ecrireDemande(d: Demande): Uint8Array<ArrayBuffer> {
  const corps = new TextEncoder().encode(JSON.stringify(d));
  const o = new Uint8Array(1 + corps.length);
  o[0] = DEMANDE;
  o.set(corps, 1);
  return o;
}
