// Les routes de la carte Fichier (docs/fichier.md § 6).

import { localActor, sessionToken } from "./api";
import { routesCode } from "./codeApi";
import type { Classeur, Infos, Source } from "./fichier";

export function fichierApi(projet: string) {
  const { adresse, appeler } = routesCode(projet);
  const lire = <T>(route: string, q: Parameters<typeof adresse>[1]) => appeler<T>("GET", route, q);
  return {
    infos: (chemin: string, source?: Source | null) => lire<Infos>("/infos", { chemin, ...source }),
    octets: (chemin: string, source?: Source | null) => appeler<Blob>("GET", "/octets", { chemin, ...source }, undefined, true),
    /** Remplace le fichier, si `base` est encore son empreinte (409 sinon). */
    remplacer: (chemin: string, octets: Blob, base: string) =>
      appeler<{ empreinte: string }>("PUT", "/octets", { chemin, base, nom: localActor().name }, octets),
    pageHtml: (chemin: string, source: Source | null) => lire<{ adresse: string }>("/page-html", { chemin, ...source }),
    classeur: (chemin: string, feuille: string | null, source: Source | null) =>
      lire<Classeur>("/classeur", { chemin, feuille: feuille ?? undefined, ...source }),
    recents: () => lire<{ chemin: string; quand: string }[]>("/recents", {}),
    /** Où un lecteur trouve les octets ; `empreinte` : une autre à chaque
     * contenu, pour ne rien relire de l'ancien. */
    adresse: (chemin: string, source: Source | null, empreinte: string) => adresse("/octets", { chemin, ...source, e: empreinte }),
    /** La même, pour un lecteur qui n'envoie pas d'en-tête. */
    avecJeton: (chemin: string, source: Source | null, empreinte: string) =>
      adresse("/octets", { chemin, ...source, e: empreinte, token: sessionToken() }),
    telechargement: (chemin: string, source: Source | null) =>
      adresse("/octets", { chemin, ...source, telecharger: 1, token: sessionToken() }),
  };
}

export type FichierApi = ReturnType<typeof fichierApi>;
