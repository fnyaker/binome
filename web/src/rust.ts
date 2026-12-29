// Le Rust des cartes et des flux vu de l'interface (docs/rust.md) : où en est un
// module, ce qu'en dit la carte, les crates permises.

import { tr, trn } from "./langues/langue";

/** Une erreur du compilateur. */
export interface DiagnosticRust {
  message: string;
  ligne: number | null;
  colonne: number | null;
  aide?: string;
}

/** Où en est le module d'une carte (`GET …/cartes/{id}/rust`). */
export interface EtatRust {
  phase: "compile" | "prete" | "echec" | "impossible";
  erreurs?: DiagnosticRust[];
  /** Pourquoi rien n'a pu être compilé. */
  raison?: string;
  /** La carte tourne avec le dernier module qui marchait. */
  ancien: boolean;
  /** Le module que reçoit la page, nommé par ses octets. */
  module?: string;
}

/** Une crate connue, à cocher dans les réglages. */
export interface CrateConnue {
  /** `nom@version`, options comprises (`serde@1+derive`). */
  crate: string;
  role: string;
  licence: string;
}

/** Ce que l'en-tête de la carte en dit ; `null` : tout va bien. */
export function marqueRust(e: EtatRust | null): string | null {
  switch (e?.phase) {
    case "compile":
      return tr("Rust : compilation…");
    case "echec":
      return trn(e.erreurs?.length ?? 0, "Rust : {n} erreur", "Rust : {n} erreurs");
    case "impossible":
      return tr("Rust : pas compilé");
    default:
      return null;
  }
}

/** « lib.rs, ligne 3, colonne 5 », ce qu'on en sait. */
export const lieuRust = (d: DiagnosticRust): string =>
  ["lib.rs", d.ligne && tr("ligne {ligne}", { ligne: d.ligne }), d.ligne && d.colonne && tr("colonne {colonne}", { colonne: d.colonne })].filter(Boolean).join(", ");

/** Cet état donne-t-il une autre page que celle chargée avec l'état `page` ? Une
 * carte qui a déjà ce module n'a pas à se recharger. */
export const rechargeRust = (e: EtatRust, page: EtatRust | null): boolean => {
  if (e.phase === "compile" || !page) return false;
  return e.module ? e.module !== page.module : e.raison !== page.raison || e.phase !== page.phase;
};

/** Le nom d'une crate permise, sans sa version. */
export const nomCrate = (c: string): string => c.split("@")[0];

/** Coche ou décoche une crate connue ; celle du même nom part avec elle. */
export function basculerCrate(liste: string[], crate: string): string[] {
  const reste = liste.filter((c) => nomCrate(c) !== nomCrate(crate));
  return reste.length < liste.length ? reste : [...liste, crate];
}

/** Les crates que l'humain a écrites lui-même. */
export const autresCrates = (liste: string[], connues: CrateConnue[]): string[] => {
  const noms = connues.map((c) => nomCrate(c.crate));
  return liste.filter((c) => !noms.includes(nomCrate(c)));
};

/** Le manifeste (en JSON) avec cette crate en plus ou en moins ; `null` s'il ne se lit pas. */
export function crateDuManifeste(manifeste: string, nom: string): string | null {
  const m = lireManifeste(manifeste);
  if (!m) return null;
  const avant = cratesDuManifeste(manifeste);
  const crates = avant.includes(nom) ? avant.filter((c) => c !== nom) : [...avant, nom];
  if (crates.length > 0) m.crates = crates;
  else delete m.crates;
  return JSON.stringify(m, null, 2);
}

/** Les crates que demande le manifeste. */
export function cratesDuManifeste(manifeste: string): string[] {
  const crates = lireManifeste(manifeste)?.crates;
  return Array.isArray(crates) ? crates.filter((c) => typeof c === "string") : [];
}

function lireManifeste(texte: string): Record<string, unknown> | null {
  try {
    const m: unknown = JSON.parse(texte || "{}");
    return typeof m === "object" && !Array.isArray(m) ? (m as Record<string, unknown> | null) : null;
  } catch {
    return null;
  }
}

/** Le premier module d'une carte qui n'en a pas : de quoi compiler et essayer. */
// pas-un-texte : du code, son commentaire est traduit
export const DEPART_RUST = `use binome::Json;

// ${tr("Dans l'onglet JS :")} const module = await binome.rust(); module.calculer({ valeur: 2 })
fn calculer(entree: Json) -> f64 {
    entree["valeur"].nombre().unwrap_or(0.0) * 2.0
}

binome::exporter!(calculer);
`;

/** Le premier programme d'une étape de flux. */
export const DEPART_PROGRAMME = `fn main() {
    // ${tr("Ce que reçoit l'étape : entree, precedent, et ce qu'a donné chaque étape.")}
    let entree = binome::entree();
    binome::rendre(entree["precedent"].clone());
}
`;
