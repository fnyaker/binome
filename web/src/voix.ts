// Saisie vocale côté page : enregistrement en WAV, insertion du texte dicté,
// état des modèles (voir docs/voix.md). Le mélange en mono, le
// rééchantillonnage à 16 kHz et la transcription se font dans le moteur, en
// Rust : la page n'envoie que le son tel que le navigateur l'a décodé.

import type { ModelProgress, Transcript, VoiceModel, VoiceTool } from "./api";
import { keyName, parseShortcut } from "./securite";
import { region, tr, trn } from "./langues/langue";

/** Écrit des canaux en WAV PCM 16 bits entrelacés (au-delà de ±1 : écrêté). */
export function encodeWav(channels: Float32Array[], rate: number): ArrayBuffer {
  const n = channels.length;
  const frames = channels[0].length;
  const data = frames * n * 2;
  const buf = new ArrayBuffer(44 + data);
  const v = new DataView(buf);
  const text = (at: number, s: string) => [...s].forEach((c, i) => v.setUint8(at + i, c.charCodeAt(0)));
  text(0, "RIFF");
  v.setUint32(4, 36 + data, true);
  text(8, "WAVEfmt ");
  v.setUint32(16, 16, true);
  v.setUint16(20, 1, true);
  v.setUint16(22, n, true);
  v.setUint32(24, rate, true);
  v.setUint32(28, rate * n * 2, true);
  v.setUint16(32, n * 2, true);
  v.setUint16(34, 16, true);
  text(36, "data");
  v.setUint32(40, data, true);
  let at = 44;
  for (let f = 0; f < frames; f++) {
    for (const c of channels) {
      const s = Math.max(-1, Math.min(1, c[f]));
      // Stryker disable next-line EqualityOperator : en 0, les deux échelles donnent 0.
      v.setInt16(at, Math.trunc(s < 0 ? s * 32_768 : s * 32_767), true);
      at += 2;
    }
  }
  return buf;
}

/** Insère le texte dicté au curseur, séparé de ses voisins par une espace. */
export function insertText(text: string, caret: number, dicte: string): { text: string; caret: number } {
  const mots = dicte.trim();
  if (mots === "") return { text, caret };
  const avant = text.slice(0, caret);
  const apres = text.slice(caret);
  const gauche = avant === "" || /\s$/.test(avant) ? "" : " ";
  const droite = apres === "" || /^\s/.test(apres) ? "" : " ";
  return { text: avant + gauche + mots + droite + apres, caret: avant.length + gauche.length + mots.length };
}

/** Pourquoi rien n'est arrivé dans le champ, ou `null` si du texte est venu. */
export function transcriptNote(t: Transcript): string | null {
  if (t.text.trim() !== "") return null;
  return t.heard ? tr("Aucun mot reconnu : parle plus près du micro, ou vérifie la langue dans Réglages, Voix.") : RIEN_ENTENDU;
}

export const RIEN_ENTENDU =
  tr("Rien entendu. Vérifie que le bon micro est choisi dans le navigateur, et qu'il n'est pas coupé.");

/** Pourquoi le navigateur n'ouvre pas le micro, et quoi faire. */
export function erreurMicro(e: unknown): string {
  const nom = (e as Error).name;
  if (nom === "NotAllowedError")
    return tr("Le navigateur refuse le micro : autorise-le pour cette page (icône à gauche de l'adresse), puis recommence.");
  if (nom === "NotFoundError") return tr("Aucun micro trouvé : branche-en un, puis recommence.");
  if (nom === "NotReadableError") return tr("Le micro est pris par une autre application : ferme-la, puis recommence.");
  // Hors HTTPS et de localhost, le navigateur ne montre pas du tout les micros.
  if (!navigator.mediaDevices) return tr("Ce navigateur ne donne le micro qu'à une page en HTTPS.");
  return tr("Le micro ne s'ouvre pas : {erreur}", { erreur: e instanceof Error ? e.message : String(e) });
}

/** Le PC est injoignable : `fetch` échoue, ou le relais répond à sa place. */
export const horsLigne = (e: unknown): boolean =>
  e instanceof TypeError || (e instanceof Error && /^50[24] /.test(e.message));

/** `m:ss`. */
export const duree = (secondes: number): string =>
  `${Math.floor(secondes / 60)}:${String(Math.floor(secondes) % 60).padStart(2, "0")}`;

/** L'état des dictées gardées sur l'appareil, en mots. */
export function enAttente(n: number, coupe: boolean): string {
  if (!coupe) return trn(n, "{n} dictée gardée sur cet appareil.", "{n} dictées gardées sur cet appareil.");
  return trn(
    n,
    "{n} dictée gardée sur cet appareil : elle part dès que le PC répond.",
    "{n} dictées gardées sur cet appareil : elles partent dès que le PC répond.",
  );
}

/** Une taille en Mo (une décimale sous 10 Mo) ou en Go. */
export function formatSize(bytes: number): string {
  const mo = bytes / 1_000_000;
  const dixieme = (n: number) => n.toLocaleString(region(), { minimumFractionDigits: 1, maximumFractionDigits: 1 });
  if (mo >= 1000) return tr("{taille} Go", { taille: dixieme(mo / 1000) });
  return tr("{taille} Mo", { taille: mo < 10 ? dixieme(mo) : Math.round(mo) });
}

/** Pour cent, arrondi vers le bas (100 % seulement quand tout est là). */
export function percent(received: number, total: number): number {
  return total > 0 ? Math.floor((received * 100) / total) : 0;
}

/** Applique un événement du flux de progression à la liste des modèles. */
export function applyProgress(models: VoiceModel[], p: ModelProgress): VoiceModel[] {
  return models.map((m) =>
    m.id === p.id
      ? { ...m, state: p.state, received: p.received, message: p.message, removable: p.state !== "absent" }
      : m,
  );
}

/** L'état d'un modèle, en mots. */
export function modelState(m: VoiceModel): string {
  const base = {
    absent: tr("à installer"),
    installed: m.source === null ? tr("installé") : tr("installé par {source}", { source: m.source }),
    partial: tr("en partie téléchargé ({percent} %)", { percent: percent(m.received, m.size) }),
    downloading: tr("téléchargement : {percent} %", { percent: percent(m.received, m.size) }),
    error: m.message === null ? tr("erreur") : tr("erreur : {message}", { message: m.message }),
  }[m.state];
  if (m.usable || m.reason === null) return base;
  return m.state === "installed" ? tr("{base}, inutilisable : {raison}", { base, raison: m.reason }) : tr("{base} (inutilisable : {raison})", { base, raison: m.reason });
}

/** Les modèles de transcription à proposer quand aucun n'est prêt : celui que
 * l'humain a choisi, sinon tous ceux du catalogue qui marchent sur ce PC. */
export function proposals(models: VoiceModel[], choisi?: string): VoiceModel[] {
  const libres = models.filter((m) => m.usage === "transcription" && m.source === null && m.state !== "installed" && m.usable);
  const voulu = libres.filter((m) => m.id === choisi);
  return voulu.length > 0 ? voulu : libres;
}

/** Les voix à installer, parmi celles que ce PC sait lire. */
export const modelesDeLecture = (models: VoiceModel[]): VoiceModel[] =>
  models.filter((m) => m.usage === "lecture" && m.state !== "installed" && m.usable);

/** Ce qui manque à ce PC pour se servir des modèles de cet usage. */
export const empechement = (models: VoiceModel[], usage: VoiceModel["usage"]): string | null =>
  models.find((m) => m.usage === usage && !m.usable && m.reason !== null)?.reason ?? null;

interface KeyLike {
  key: string;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
}

/** Relâcher la touche du raccourci, ou une de ses touches de modification,
 * arrête « maintenir pour parler ». */
export function isRelease(e: KeyLike, shortcut: string): boolean {
  const s = parseShortcut(shortcut);
  if (s === null) return false;
  return (
    keyName(e.key) === s.key ||
    (e.key === "Control" && s.ctrl) ||
    (e.key === "Alt" && s.alt) ||
    (e.key === "Shift" && s.shift) ||
    (e.key === "Meta" && s.meta)
  );
}

/** Comment dicter avec l'outil du PC. */
export function toolHint(t: VoiceTool): string {
  if (t.shortcut !== null) return tr("{name} écrit dans le champ : {shortcut} pour dicter.", { name: t.name, shortcut: t.shortcut });
  if (!t.controllable) return tr("{name} écrit dans le champ : utilise son raccourci pour dicter.", { name: t.name });
  return tr("{name} écrit dans le champ ; le bouton « Dicter » le déclenche.", { name: t.name });
}

const FORMATS = ["audio/webm;codecs=opus", "audio/ogg;codecs=opus", "audio/mp4"];

/** Le premier format d'enregistrement connu du navigateur (`""` : le sien). */
export function pickMime(isSupported: (mime: string) => boolean): string {
  return FORMATS.find(isSupported) ?? "";
}

/** Un appui plus long que cela est « maintenir pour parler » : relâcher
 * arrête. Plus court, la dictée dure jusqu'au second appui. */
export const APPUI_LONG = 400;
