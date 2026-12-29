// Le back-end d'une carte vu de l'interface (docs/back-end.md) : où il en est,
// ce qu'en dit la carte, son langage et son premier programme.

import { tr } from "./langues/langue";

export type PhaseBackend = "arrete" | "accord" | "preparation" | "marche" | "echec" | "refuse";

/** Où en est un back-end (`GET …/cartes/{id}/backend`). */
export interface EtatBackend {
  phase: PhaseBackend;
  /** L'étape en cours, ou pourquoi il ne tourne pas. */
  raison?: string;
}

/** Son état et ce qu'il affiche ; `etat` est `null` pour une carte sans back-end. */
export interface VueBackend {
  etat: EtatBackend | null;
  journal: string;
}

const LIBELLES: Record<PhaseBackend, string> = {
  arrete: tr("arrêté"),
  accord: tr("attend ton accord"),
  preparation: tr("démarre…"),
  marche: tr("en marche"),
  echec: tr("en échec"),
  refuse: tr("droits refusés"),
};

export const libelleBackend = (e: EtatBackend): string => tr("Back-end : {valeur}", { valeur: LIBELLES[e.phase] });

/** Ce que l'en-tête de la carte en dit ; `null` : tout va bien. Arrêté sans
 * raison, il partira au premier besoin. */
export function marqueBackend(e: EtatBackend | null): string | null {
  if (!e || e.phase === "marche" || (e.phase === "arrete" && !e.raison)) return null;
  return libelleBackend(e);
}

/** Faut-il que l'humain s'en occupe ? */
export const backendEnDefaut = (e: EtatBackend): boolean => e.phase === "echec" || e.phase === "refuse";

export type LangageBackend = "python" | "javascript";

/** Ce que le manifeste (en JSON) dit du back-end ; `null` : rien, ou illisible. */
export function backendDuManifeste(manifeste: string): { langage?: LangageBackend; image?: string } | null {
  const b = lireManifeste(manifeste)?.backend as Record<string, unknown> | null | undefined;
  if (typeof b !== "object" || b === null) return null;
  if (typeof b.image === "string") return { image: b.image };
  return { langage: b.langage === "javascript" ? "javascript" : "python" };
}

/** Le manifeste avec un back-end dans ce langage ; `null` s'il ne se lit pas. */
export function avecBackend(manifeste: string, langage: LangageBackend): string | null {
  const m = lireManifeste(manifeste);
  return m && JSON.stringify({ ...m, backend: { langage } }, null, 2);
}

function lireManifeste(texte: string): Record<string, unknown> | null {
  try {
    const m: unknown = JSON.parse(texte || "{}");
    return typeof m === "object" && !Array.isArray(m) ? (m as Record<string, unknown> | null) : null;
  } catch {
    return null;
  }
}

/** Le premier programme d'une carte qui n'en a pas : de quoi essayer. */
export const DEPART_BACKEND: Record<LangageBackend, string> = {
  python: `import binome


# ${tr("Dans l'onglet JS :")} await binome.backend.appeler("calculer", { valeur: 2 })
@binome.repondre_a("calculer")
def calculer(donnees):
    return donnees["valeur"] * 2
`,
  javascript: `import binome from "binome";

// ${tr("Dans l'onglet JS :")} await binome.backend.appeler("calculer", { valeur: 2 })
binome.repondreA("calculer", (donnees) => donnees.valeur * 2);
`,
};

/** Le moteur arrête un back-end deux minutes après le dernier signe d'une page. */
export const SIGNE_MS = 30_000;

/** Fait signe tant que la carte est affichée ; rend de quoi cesser. */
export function faireSigne(signe: () => void, visible: () => boolean): () => void {
  const dire = () => {
    if (visible()) signe();
  };
  dire();
  const horloge = setInterval(dire, SIGNE_MS);
  return () => clearInterval(horloge);
}

/** L'état affiché vient de deux chemins : les messages du moteur, dans l'ordre,
 * et les réponses aux demandes, qu'un message peut dépasser en route. Une réponse
 * dépassée ne remplace pas ce qu'il a dit. */
export function suivreBackend(poser: (e: EtatBackend | null) => void) {
  let messages = 0;
  return {
    message(e: EtatBackend | null) {
      // Stryker disable next-line AssignmentOperator: équivalent, seul compte qu'il change.
      messages += 1;
      poser(e);
    },
    async reponse(demande: Promise<VueBackend>) {
      const avant = messages;
      try {
        const { etat } = await demande;
        if (messages === avant) poser(etat);
      } catch {
        // Le prochain message le dira.
      }
    },
  };
}
