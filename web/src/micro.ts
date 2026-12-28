// Ouvre le micro en continu et rend son son, en 16 bits mono.

import { createSignal } from "solid-js";

/** Qui tient le micro : la dictée et la conversation ne l'ouvrent pas ensemble. */
export const [microTenu, tenirMicro] = createSignal<"dictee" | "conversation" | null>(null);
/** Ce que l'humain voulait faire quand il manquait un modèle : une proposition à la fois. */
export const [propose, setPropose] = createSignal<"dicter" | "converser" | null>(null);

/** La touche « maintenir pour parler » a rouvert le fil replié : la dictée
 * commence dès qu'il est là. De même avec le raccourci de l'icône, sans touche
 * à relâcher. */
export const [appelee, setAppelee] = createSignal<"touche" | "raccourci" | null>(null);

export interface MicroOuvert {
  frequence: number;
  fermer: () => void;
}

/** 16 kHz si le navigateur le permet : c'est ce que lisent les modèles, et
 * trois fois moins à envoyer. Firefox refuse un micro d'une autre fréquence
 * que celle de son contexte : on prend alors la sienne, le moteur convertit. */
function brancher(flux: MediaStream): { ctx: AudioContext; source: MediaStreamAudioSourceNode } {
  const ctx = new AudioContext({ sampleRate: 16_000 });
  try {
    return { ctx, source: ctx.createMediaStreamSource(flux) };
  } catch {
    void ctx.close();
    const natif = new AudioContext();
    return { ctx: natif, source: natif.createMediaStreamSource(flux) };
  }
}

/** `perdu` : le micro s'est arrêté de lui-même (débranché, permission retirée). */
export async function ouvrirMicro(surSon: (son: ArrayBuffer) => void, perdu: () => void): Promise<MicroOuvert> {
  const flux = await navigator.mediaDevices.getUserMedia({
    audio: { noiseSuppression: true, echoCancellation: true, autoGainControl: true },
  });
  const pistes = flux.getTracks();
  let ctx: AudioContext | undefined;
  const fermer = () => {
    for (const p of pistes) {
      p.onended = null;
      p.stop();
    }
    if (ctx && ctx.state !== "closed") void ctx.close();
  };
  try {
    const branche = brancher(flux);
    ctx = branche.ctx;
    await ctx.audioWorklet.addModule("/micro.js");
    const noeud = new AudioWorkletNode(ctx, "micro", { numberOfOutputs: 0 });
    noeud.port.onmessage = (e: MessageEvent<ArrayBuffer>) => surSon(e.data);
    branche.source.connect(noeud);
    for (const p of pistes) p.onended = perdu;
    await ctx.resume();
    return { frequence: ctx.sampleRate, fermer };
  } catch (e) {
    fermer();
    throw e;
  }
}
