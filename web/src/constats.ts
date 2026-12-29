// Ce qu'un serveur de langage trouve dans un fichier (docs/code.md § 6), vu de
// l'éditeur.

import { tr } from "./langues/langue";

export type Gravite = "erreur" | "avertissement" | "info" | "indice";

/** Une remarque ; lignes et colonnes partent de 1. */
export interface Constat {
  ligne: number;
  colonne: number;
  finLigne: number;
  finColonne: number;
  gravite: Gravite;
  texte: string;
  source: string;
}

export interface RapportCode {
  chemin: string;
  etat: "coupe" | "sans" | "absent" | "erreur" | "analyse" | "pret";
  /** Pourquoi il n'y a pas de serveur, ou pourquoi il est tombé. */
  raison: string | null;
  empreinte: string;
  constats: Constat[];
}

const SEVERITES = { erreur: "error", avertissement: "warning", info: "info", indice: "hint" } as const;

/** Les remarques à leur place dans ce texte ; celles d'un texte un peu
 * différent restent dans ses bornes. */
export function placer(constats: Constat[], texte: string) {
  const debuts = [0];
  for (const m of texte.matchAll(/\n/g)) debuts.push(m.index + 1);
  const place = (ligne: number, colonne: number) => {
    if (ligne > debuts.length) return texte.length;
    const fin = (debuts[ligne] ?? texte.length + 1) - 1;
    return Math.min(debuts[ligne - 1] + colonne - 1, fin);
  };
  return constats.map((c) => {
    const from = place(c.ligne, c.colonne);
    const to = Math.max(from, place(c.finLigne, c.finColonne));
    return { from, to, severity: SEVERITES[c.gravite], message: c.texte, source: c.source };
  });
}

const compte = (n: number, mot: string) => (n > 0 ? [`${n} ${mot}${n > 1 ? "s" : ""}`] : []);

/** Les remarques, comptées en une ligne. */
export function bilanConstats(constats: Constat[]): string {
  const de = (g: Gravite) => constats.filter((c) => c.gravite === g).length;
  const mots = [
    ...compte(de("erreur"), "erreur"),
    ...compte(de("avertissement"), "avertissement"),
    ...compte(de("info") + de("indice"), "remarque"),
  ];
  return mots.join(", ") || tr("Rien à signaler");
}

const REPRISE_MS = 2000;
/** Un projet énorme peut demander des minutes ; pas plus de tant de questions. */
const ESSAIS = 60;

/** Demande un rapport, et redemande tant que le serveur lit encore. Rend de
 * quoi s'arrêter. */
export function suivreConstats(lire: () => Promise<RapportCode>, poser: (r: RapportCode | null) => void): () => void {
  let fini = false;
  let reprise: ReturnType<typeof setTimeout> | undefined;
  const demander = async (reste: number) => {
    const r = await lire().catch(() => null);
    if (fini) return;
    poser(r);
    if (r?.etat === "analyse" && reste > 1) reprise = setTimeout(() => void demander(reste - 1), REPRISE_MS);
  };
  void demander(ESSAIS);
  return () => {
    fini = true;
    clearTimeout(reprise);
  };
}
