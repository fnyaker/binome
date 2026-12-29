// Le badge de confiance (docs/apprentissage.md § 4) : la dernière ligne d'une
// réponse, écrite par l'agent quand le réglage est allumé
// (crates/binome-core/src/apprentissage.rs), montrée à part du texte.

import type { Plage } from "./liaisonCode";

export interface Badge {
  niveau: "haute" | "moyenne" | "basse";
  /** Ce qui est incertain ; vide : rien. */
  incertain: string;
  sources: string[];
}

/** La ligne, avec les mots d'une langue : ceux de la consigne, dans
 * `apprentissage.rs` et sa traduction. */
const ligneDe = (mots: { confiance: string; niveaux: string; incertain: string }) =>
  new RegExp(
    `^${mots.confiance}\\s*: *(${mots.niveaux})(?:\\. *(?:${mots.incertain}\\s*: *(.*?))?(?:\\.? *Sources?\\s*: *(.*?))?)?\\.?$`,
    "i",
  );
/** Le projet a pu changer de langue : toutes se lisent, toujours. */
const LIGNES = [
  // pas-un-texte : des mots reconnus
  ligneDe({ confiance: "Confiance", niveaux: "haute|moyenne|basse", incertain: "Incertain" }),
  // pas-un-texte : des mots reconnus
  ligneDe({ confiance: "Confidence", niveaux: "high|medium|low", incertain: "Uncertain" }),
];
const NIVEAUX: Record<string, Badge["niveau"]> = {
  haute: "haute",
  moyenne: "moyenne",
  basse: "basse",
  high: "haute",
  medium: "moyenne",
  low: "basse",
};
const VIDES = ["rien", "aucune", "aucun", "nothing", "none"];

/** Sans le point final ni les mots qui disent qu'il n'y a rien. */
const utile = (texte = "") => (VIDES.includes(texte.trim().toLowerCase()) ? "" : texte.trim());

export function extraire(texte: string): { texte: string; badge: Badge | null } {
  const entier = texte.trimEnd();
  const debut = entier.lastIndexOf("\n") + 1;
  // L'emphase et le code n'ont pas de sens dans un badge.
  const ligne = entier.slice(debut).replace(/[*`]/g, "").replace(/\u00a0/g, " ").trim();
  const m = LIGNES.map((l) => l.exec(ligne)).find((m) => m);
  if (!m) return { texte, badge: null };
  return {
    texte: entier.slice(0, debut).trimEnd(),
    badge: {
      niveau: NIVEAUX[m[1].toLowerCase()],
      incertain: utile(m[2]),
      sources: utile(m[3]).split(";").map((s) => s.trim()).filter(Boolean),
    },
  };
}

/** Une source qui est un fichier du projet, avec ses lignes ; sinon `null`. */
export function fichierDe(source: string): { chemin: string; lignes?: Plage } | null {
  const m = /^(?![/.]|\w+:\/\/)(\S*\.[a-z]\w*)(?::(\d+)(?:-(\d+))?)?$/i.exec(source);
  if (!m) return null;
  const [, chemin, de, a = de] = m;
  return de ? { chemin, lignes: { de: Number(de), a: Number(a) } } : { chemin };
}
