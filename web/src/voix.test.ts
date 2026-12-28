import { afterEach, describe, expect, it, vi } from "vitest";

import { choisirLangue } from "./langues/langue";
import type { ModelProgress, Transcript, VoiceModel, VoiceTool } from "./api";
import {
  RIEN_ENTENDU,
  applyProgress,
  duree,
  empechement,
  enAttente,
  encodeWav,
  erreurMicro,
  formatSize,
  horsLigne,
  insertText,
  isRelease,
  modelState,
  modelesDeLecture,
  percent,
  pickMime,
  proposals,
  toolHint,
  transcriptNote,
} from "./voix";

const model = (patch: Partial<VoiceModel> = {}): VoiceModel => ({
  id: "whisper-small",
  name: "Whisper small",
  engine: "whisper",
  usage: "transcription",
  size: 190_085_487,
  languages: "une centaine",
  license: "MIT",
  why: "Pour un petit PC.",
  source: null,
  state: "absent",
  received: 0,
  message: null,
  usable: true,
  reason: null,
  removable: false,
  ...patch,
});

const tool = (patch: Partial<VoiceTool> = {}): VoiceTool => ({
  id: "voxtype",
  name: "VoxType",
  path: "/usr/bin/voxtype",
  version: "voxtype 0.7.5",
  working: true,
  service: "active",
  shortcut: null,
  controllable: true,
  ...patch,
});

describe("enregistrement en WAV", () => {
  it("écrit un en-tête PCM 16 bits et entrelace les canaux", () => {
    const left = new Float32Array([0, 1, -1]);
    const right = new Float32Array([0.5, 2, -2]);
    const buf = encodeWav([left, right], 48_000);
    const v = new DataView(buf);
    const text = (at: number, n: number) => String.fromCharCode(...new Uint8Array(buf, at, n));
    expect(buf.byteLength).toBe(44 + 3 * 2 * 2);
    expect(text(0, 4)).toBe("RIFF");
    expect(v.getUint32(4, true)).toBe(36 + 12);
    expect(text(8, 8)).toBe("WAVEfmt ");
    expect(v.getUint32(16, true)).toBe(16);
    expect(v.getUint16(20, true)).toBe(1);
    expect(v.getUint16(22, true)).toBe(2);
    expect(v.getUint32(24, true)).toBe(48_000);
    expect(v.getUint32(28, true)).toBe(48_000 * 4);
    expect(v.getUint16(32, true)).toBe(4);
    expect(v.getUint16(34, true)).toBe(16);
    expect(text(36, 4)).toBe("data");
    expect(v.getUint32(40, true)).toBe(12);
    const samples = [0, 1, 2, 3, 4, 5].map((i) => v.getInt16(44 + 2 * i, true));
    // Gauche, droite, gauche… ; au-delà de ±1, écrêté.
    expect(samples).toEqual([0, 16_383, 32_767, 32_767, -32_768, -32_768]);
  });

  it("écrit un mono vide", () => {
    const v = new DataView(encodeWav([new Float32Array(0)], 16_000));
    expect(v.byteLength).toBe(44);
    expect(v.getUint16(22, true)).toBe(1);
    expect(v.getUint32(28, true)).toBe(32_000);
    expect(v.getUint16(32, true)).toBe(2);
  });
});

describe("texte dicté", () => {
  it("s'insère au curseur, séparé par des espaces", () => {
    expect(insertText("", 0, "bonjour")).toEqual({ text: "bonjour", caret: 7 });
    expect(insertText("Salut", 5, "ça va")).toEqual({ text: "Salut ça va", caret: 11 });
    expect(insertText("Salut ", 6, "ça va")).toEqual({ text: "Salut ça va", caret: 11 });
    expect(insertText("ab", 1, "x")).toEqual({ text: "a x b", caret: 3 });
    expect(insertText("a b", 1, "x")).toEqual({ text: "a x b", caret: 3 });
    expect(insertText("a\nb", 2, "x")).toEqual({ text: "a\nx b", caret: 3 });
    expect(insertText("fin", 3, "  x  ")).toEqual({ text: "fin x", caret: 5 });
    // Seuls les voisins immédiats comptent.
    expect(insertText("a b", 3, "x")).toEqual({ text: "a b x", caret: 5 });
    expect(insertText("a b", 0, "x")).toEqual({ text: "x a b", caret: 1 });
    // Rien à insérer : rien ne change.
    expect(insertText("abc", 1, "  ")).toEqual({ text: "abc", caret: 1 });
  });

  it("dit pourquoi rien n'est arrivé", () => {
    const t = (patch: Partial<Transcript>): Transcript => ({
      text: "", heard: true, language: "fr", duration: 1, elapsedMs: 10, model: "m", ...patch,
    });
    expect(transcriptNote(t({ text: "bonjour" }))).toBeNull();
    expect(transcriptNote(t({ heard: false }))).toBe(RIEN_ENTENDU);
    expect(RIEN_ENTENDU).toMatch(/^Rien entendu\. Vérifie/);
    expect(transcriptNote(t({}))).toContain("la langue");
    expect(transcriptNote(t({ text: "  " }))).toContain("la langue");
  });
});

describe("modèles", () => {
  it("écrit les tailles en Mo ou en Go", () => {
    expect(formatSize(885_098)).toBe("0,9 Mo");
    expect(formatSize(9_960_000)).toBe("10,0 Mo");
    expect(formatSize(10_000_000)).toBe("10 Mo");
    expect(formatSize(32_152_673)).toBe("32 Mo");
    expect(formatSize(660_024_212)).toBe("660 Mo");
    expect(formatSize(999_999_999)).toBe("1000 Mo");
    expect(formatSize(1_000_000_000)).toBe("1,0 Go");
    expect(formatSize(1_540_000_000)).toBe("1,5 Go");
  });

  it("compte la progression en pour cent", () => {
    expect(percent(0, 100)).toBe(0);
    expect(percent(42, 100)).toBe(42);
    expect(percent(999, 1000)).toBe(99);
    expect(percent(100, 100)).toBe(100);
    expect(percent(5, 0)).toBe(0);
  });

  it("applique un événement de progression au bon modèle", () => {
    const models = [model(), model({ id: "autre" })];
    const p: ModelProgress = { id: "whisper-small", state: "downloading", received: 50, total: 100, message: null };
    const next = applyProgress(models, p);
    expect(next[0]).toEqual({ ...models[0], state: "downloading", received: 50, message: null, removable: true });
    expect(next[1]).toBe(models[1]);
    expect(models[0].state).toBe("absent");
    const err = applyProgress(next, { ...p, state: "error", message: "coupé" });
    expect(err[0]).toMatchObject({ state: "error", message: "coupé", removable: true });
    expect(applyProgress(next, { ...p, state: "absent", received: 0 })[0].removable).toBe(false);
    expect(applyProgress(next, { ...p, state: "installed" })[0].removable).toBe(true);
    expect(applyProgress(models, { ...p, id: "inconnu" })).toEqual(models);
  });

  it("décrit l'état de chaque modèle", () => {
    expect(modelState(model())).toBe("à installer");
    expect(modelState(model({ state: "installed" }))).toBe("installé");
    expect(modelState(model({ state: "installed", source: "VoxType" }))).toBe("installé par VoxType");
    expect(modelState(model({ state: "partial", received: 95_000_000 }))).toBe("en partie téléchargé (49 %)");
    expect(modelState(model({ state: "downloading", received: 19_008_549 }))).toBe("téléchargement : 10 %");
    expect(modelState(model({ state: "error", message: "coupé" }))).toBe("erreur : coupé");
    expect(modelState(model({ state: "error" }))).toBe("erreur");
    expect(modelState(model({ state: "installed", usable: false, reason: "pas de moteur" }))).toBe(
      "installé, inutilisable : pas de moteur",
    );
    expect(modelState(model({ usable: false, reason: "pas de moteur" }))).toBe("à installer (inutilisable : pas de moteur)");
    expect(modelState(model({ usable: false }))).toBe("à installer");
  });

  it("propose les modèles de transcription de Binome pas encore installés", () => {
    const list = [
      model({ id: "a" }),
      model({ id: "b", state: "installed" }),
      model({ id: "c", usage: "vad" }),
      model({ id: "d", source: "VoxType" }),
      model({ id: "e", state: "partial" }),
      model({ id: "f", usable: false }),
    ];
    expect(proposals(list).map((m) => m.id)).toEqual(["a", "e"]);
    // Le modèle choisi dans les réglages, s'il est à installer.
    expect(proposals(list, "e").map((m) => m.id)).toEqual(["e"]);
    expect(proposals(list, "b").map((m) => m.id)).toEqual(["a", "e"]);
  });

  it("propose les voix à installer, jamais une que ce PC ne sait pas lire", () => {
    const list = [
      model({ id: "a" }),
      model({ id: "b", usage: "lecture" }),
      model({ id: "c", usage: "lecture", state: "installed" }),
      model({ id: "d", usage: "lecture", state: "downloading" }),
      model({ id: "e", usage: "lecture", usable: false }),
    ];
    expect(modelesDeLecture(list).map((m) => m.id)).toEqual(["b", "d"]);
  });

  it("dit ce qui manque à ce PC, pour cet usage", () => {
    const list = [
      model({ id: "a", usable: false, reason: "pour dicter" }),
      model({ id: "b", usage: "lecture", reason: "marche quand même" }),
      model({ id: "c", usage: "lecture", usable: false }),
      model({ id: "d", usage: "lecture", usable: false, reason: "ONNX Runtime introuvable" }),
    ];
    expect(empechement(list, "lecture")).toBe("ONNX Runtime introuvable");
    expect(empechement(list, "transcription")).toBe("pour dicter");
    expect(empechement(list, "vad")).toBeNull();
    expect(empechement([list[1], list[2]], "lecture")).toBeNull();
  });
});

describe("micro et outils", () => {
  it("relâche la dictée avec la touche ou une de ses touches de modification", () => {
    const k = (key: string) => ({ key, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false });
    expect(isRelease(k(" "), "Ctrl+Space")).toBe(true);
    expect(isRelease(k("Control"), "Ctrl+Space")).toBe(true);
    expect(isRelease(k("Alt"), "Ctrl+Space")).toBe(false);
    expect(isRelease(k("Alt"), "Alt+V")).toBe(true);
    expect(isRelease(k("v"), "Alt+V")).toBe(true);
    expect(isRelease(k("Shift"), "Ctrl+Shift+V")).toBe(true);
    expect(isRelease(k("Shift"), "Ctrl+V")).toBe(false);
    expect(isRelease(k("Meta"), "Meta+V")).toBe(true);
    expect(isRelease(k("Meta"), "Ctrl+V")).toBe(false);
    expect(isRelease(k("Control"), "Alt+V")).toBe(false);
    expect(isRelease(k("x"), "Ctrl+Space")).toBe(false);
    expect(isRelease(k("x"), "Ctrl+Shift+V")).toBe(false);
    expect(isRelease(k("x"), "Meta+V")).toBe(false);
    expect(isRelease(k(" "), "pas un raccourci")).toBe(false);
  });

  it("rappelle comment se servir de l'outil du PC", () => {
    expect(toolHint(tool({ shortcut: "SCROLLLOCK" }))).toBe("VoxType écrit dans le champ : SCROLLLOCK pour dicter.");
    expect(toolHint(tool({ controllable: false }))).toBe("VoxType écrit dans le champ : utilise son raccourci pour dicter.");
    expect(toolHint(tool())).toBe("VoxType écrit dans le champ ; le bouton « Dicter » le déclenche.");
  });

  it("choisit un format d'enregistrement que le navigateur connaît", () => {
    expect(pickMime(() => true)).toBe("audio/webm;codecs=opus");
    expect(pickMime((m) => m.startsWith("audio/ogg"))).toBe("audio/ogg;codecs=opus");
    expect(pickMime((m) => m === "audio/mp4")).toBe("audio/mp4");
    expect(pickMime(() => false)).toBe("");
  });

  it("dit pourquoi le micro ne s'ouvre pas, et quoi faire", () => {
    vi.stubGlobal("navigator", { mediaDevices: {} });
    const e = (nom: string) => new DOMException("Permission denied", nom);
    expect(erreurMicro(e("NotAllowedError"))).toContain("autorise-le pour cette page");
    expect(erreurMicro(e("NotFoundError"))).toContain("Aucun micro trouvé");
    expect(erreurMicro(e("NotReadableError"))).toContain("autre application");
    expect(erreurMicro(new Error("bizarre"))).toBe("Le micro ne s'ouvre pas : bizarre");
    expect(erreurMicro("bizarre")).toBe("Le micro ne s'ouvre pas : bizarre");
    vi.stubGlobal("navigator", {});
    expect(erreurMicro(new TypeError("undefined"))).toContain("HTTPS");
  });

  it("reconnaît une coupure du réseau, pas un refus du moteur", () => {
    expect(horsLigne(new TypeError("Failed to fetch"))).toBe(true);
    expect(horsLigne(new Error("502 Bad Gateway"))).toBe(true);
    expect(horsLigne(new Error("504 "))).toBe(true);
    expect(horsLigne(new Error("503 le modèle est illisible"))).toBe(false);
    expect(horsLigne(new Error("409 code 502 "))).toBe(false);
    expect(horsLigne("502 ")).toBe(false);
  });

  it("écrit une durée et ce qui attend", () => {
    expect([0, 9.9, 60, 605].map(duree)).toEqual(["0:00", "0:09", "1:00", "10:05"]);
    expect(enAttente(1, true)).toBe("1 dictée gardée sur cet appareil : elle part dès que le PC répond.");
    expect(enAttente(2, true)).toBe("2 dictées gardées sur cet appareil : elles partent dès que le PC répond.");
    expect(enAttente(1, false)).toBe("1 dictée gardée sur cet appareil.");
    expect(enAttente(2, false)).toBe("2 dictées gardées sur cet appareil.");
  });
});
afterEach(() => vi.unstubAllGlobals());

it("écrit une taille à la façon de la région", () => {
  choisirLangue("en", { "{taille} Go": "{taille} GB", "{taille} Mo": "{taille} MB" });
  expect([1_500_000, 32_152_673, 1_500_000_000].map(formatSize)).toEqual(["1.5 MB", "32 MB", "1.5 GB"]);
  choisirLangue("fr", {});
});
