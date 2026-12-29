// Joue les sons de la lecture à voix haute (docs/lecture.md).

import { tr } from "./langues/langue";

/** Un navigateur qui refuse le son ne répond pas : on n'attend pas plus (ms). */
const PATIENCE = 1000;

export const SON_BLOQUE = tr("Le navigateur bloque le son tant que tu n'as pas touché la page : appuie sur « Lire » sous un message.");

let ctx: AudioContext | null = null;

/** Ouvre le haut-parleur ; un geste de l'humain (clic, touche) l'autorise pour
 * toute la page. */
export async function ouvrirHautParleur(): Promise<AudioContext> {
  ctx ??= new AudioContext();
  const ici = ctx;
  if (ici.state !== "running") {
    let minuteur: ReturnType<typeof setTimeout> | undefined;
    const trop = new Promise<void>((r) => (minuteur = setTimeout(r, PATIENCE)));
    await Promise.race([ici.resume(), trop]);
    clearTimeout(minuteur);
    if ((ici.state as string) !== "running") throw new Error(SON_BLOQUE);
  }
  return ici;
}

/** Joue un son jusqu'au bout, ou jusqu'à l'abandon. */
export async function jouer(son: ArrayBuffer, signal: AbortSignal): Promise<void> {
  const c = await ouvrirHautParleur();
  const tampon = await c.decodeAudioData(son);
  if (signal.aborted) return;
  const source = c.createBufferSource();
  source.buffer = tampon;
  source.connect(c.destination);
  await new Promise<void>((fini) => {
    source.onended = () => fini();
    signal.addEventListener("abort", () => {
      source.stop();
      fini();
    });
    source.start();
  });
}
