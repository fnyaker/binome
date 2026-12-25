// Les dictées gardées sur l'appareil tant qu'elles ne sont pas transcrites
// (docs/voix.md, « Réseau coupé ») : une coupure, ou une page fermée, ne perd
// pas ce qui a été dit. Le son reste dans le cache du navigateur.

const CACHE = "binome-dictees";
const dossier = (projet: string) => `/dictees/${encodeURIComponent(projet)}/`;

export interface Dictee {
  cle: string;
  son: Blob;
}

/** Garde un son ; rend sa clé. */
export async function garder(projet: string, son: Blob): Promise<string> {
  const cle = dossier(projet) + crypto.randomUUID();
  await (await caches.open(CACHE)).put(cle, new Response(son));
  return cle;
}

/** Les dictées du projet, de la plus ancienne à la plus récente. */
export async function lister(projet: string): Promise<Dictee[]> {
  const c = await caches.open(CACHE);
  const sortie: Dictee[] = [];
  for (const demande of await c.keys()) {
    const cle = new URL(demande.url).pathname;
    if (cle.startsWith(dossier(projet))) sortie.push({ cle, son: await (await c.match(demande))!.blob() });
  }
  return sortie;
}

export async function jeter(cle: string): Promise<void> {
  await (await caches.open(CACHE)).delete(cle);
}

/** Traite chaque dictée du projet, une à la fois, même avec plusieurs onglets :
 * le verrou évite qu'une dictée soit écrite deux fois. `traiter` jette la
 * dictée réussie ; s'il échoue, on s'arrête et l'erreur remonte. */
export async function vider(projet: string, traiter: (d: Dictee) => Promise<void>): Promise<void> {
  await navigator.locks.request(CACHE, async () => {
    for (const d of await lister(projet)) await traiter(d);
  });
}
