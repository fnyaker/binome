// La bibliothèque `occt` des cartes (global `Occt`) : OpenCascade dans un
// ouvrier (Worker). Trianguler une pièce de CAO prend des secondes, et la page
// de la carte doit continuer de répondre (docs/cartes.md § 3).

import { traducteur } from "../langues/petit";
import en from "./occt.en.json";
import type { LireCao, ResultatCao } from "./trois/lire";

const { texte } = traducteur({ en });

/** Le code de l'ouvrier : il charge OpenCascade, lit le fichier et répond. */
const OUVRIER = `onmessage = async ({ data: { racine, wasm, octets, sorte } }) => {
  try {
    importScripts(racine + "occt-import-js.js");
    const occt = await occtimportjs({ wasmBinary: wasm });
    postMessage({ resultat: occt["Read" + sorte + "File"](new Uint8Array(octets), null) });
  } catch (e) {
    postMessage({ erreur: String((e && e.message) || e) });
  }
};`;

const arret = (raison: string) => new Error(texte("OpenCascade s'est arrêté : {raison}", { raison }));

/** Un lecteur de CAO dont le code est servi sous `racine`. Une nouvelle
 * lecture arrête celle d'avant. */
export function lecteur(racine = `${location.origin}/bibliotheques/`): LireCao {
  let wasm: Promise<ArrayBuffer> | null = null;
  let arreter = () => {};
  const charger = async () => {
    const r = await fetch(`${racine}occt-import-js.wasm`);
    if (!r.ok) throw new Error(texte("OpenCascade ne se charge pas."));
    return r.arrayBuffer();
  };
  return async (sorte, octets) => {
    arreter();
    const adresse = URL.createObjectURL(new Blob([OUVRIER], { type: "text/javascript" }));
    const ouvrier = new Worker(adresse);
    try {
      return await new Promise<ResultatCao>((ok, non) => {
        arreter = () => non(new Error(texte("Une lecture plus récente a pris la place.")));
        ouvrier.onmessage = ({ data }) => (data.erreur === undefined ? ok(data.resultat) : non(arret(data.erreur)));
        ouvrier.onerror = (e) => non(arret(e.message));
        wasm ??= charger();
        wasm.then(
          (w) => ouvrier.postMessage({ racine, wasm: w, octets, sorte }),
          (e) => {
            // La prochaine lecture réessaiera.
            wasm = null;
            non(e);
          },
        );
      });
    } finally {
      ouvrier.terminate();
      URL.revokeObjectURL(adresse);
    }
  };
}
