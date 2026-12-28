// Relire ce que le moteur range après coup : un geste part par la
// synchronisation, et son effet (une version) peut arriver après la demande.

const PREMIERE_MS = 300;
const ESSAIS = 5;

/** Lit après une pause, de plus en plus longue, jusqu'à ce que `venu` ;
 * au bout de quelques essais, rend ce qu'il y a. */
export async function relire<T>(
  lire: () => Promise<T>,
  venu: (lu: T) => boolean,
  pause: (ms: number) => Promise<unknown> = (ms) => new Promise((ok) => setTimeout(ok, ms)),
): Promise<T> {
  for (let n = 1; ; n++) {
    await pause(PREMIERE_MS * 2 ** (n - 1));
    const lu = await lire();
    if (n >= ESSAIS || venu(lu)) return lu;
  }
}
