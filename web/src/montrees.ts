// Les versions que les agents ont montrées (docs/apercu.md § 6) : l'avis de
// l'humain, l'état de leurs tests, et l'image d'avant à comparer.

import { direDuree } from "./flux/recits";
import { tr, trn } from "./langues/langue";

export type EtatTests = "apres-avis" | "accord" | "en-cours" | "reussis" | "echoues" | "coupes" | "absents";

/** Une des façons de faire, montrées côte à côte pour que l'humain en garde une. */
export interface Variante {
  id: string;
  nom: string;
  /** Sa page dans l'application. */
  chemin: string;
  image: boolean;
  choisie: boolean;
}

/** Les tests qu'un fichier a perdus. */
export interface Recul {
  fichier: string;
  tests: string[];
  ecartes: string[];
  verifications: string[];
}

/** Un petit défaut glissé dans une ligne changée. */
export interface Defaut {
  fichier: string;
  ligne: number;
  avant: string;
  apres: string;
}

export interface Detection {
  etat: "en-cours" | "finie" | "coupee" | "absente";
  prevus: number;
  essayes: number;
  /** Ceux qu'aucun test n'a vus. */
  survivants: Defaut[];
  raison: string;
}

/** Une version montrée, telle que le moteur l'envoie. */
export interface VersionMontree {
  id: string;
  quand: string;
  recette: string;
  /** L'agent qui la montre : son id, et son nom ce jour-là. */
  agent: string;
  nom: string;
  question: string;
  avis: { choix: "bon" | "changer" | "annuler"; texte: string; quand: string } | null;
  tests: {
    etat: EtatTests;
    commande: string;
    /** En secondes, une fois finis. */
    duree: number | null;
    resume: string;
    /** Pourquoi ils ne sont pas partis, ou pas allés au bout. */
    raison: string;
    /** Ils ont donné l'autre résultat sur le même code. */
    instables: boolean;
  };
  image: boolean;
  /** Vide : une seule façon de faire. */
  variantes: Variante[];
  /** Ce que les tests ont perdu depuis la dernière bonne version. */
  reculs: Recul[];
  reculsVus: boolean;
  /** Les tests qui semblent ne rien vérifier. */
  creux: string[];
  nombre: number;
  /** Ce que les tests attrapent, une fois éprouvés. */
  detection: Detection | null;
}

/** Les versions d'une application, la plus récente d'abord. */
export const versionsDe = (versions: VersionMontree[], recette: string): VersionMontree[] =>
  versions.filter((v) => v.recette === recette);

/** Où en est l'essai des petits défauts, en une phrase. */
export function direDetection(d: Detection): string {
  const rates = d.survivants.length;
  switch (d.etat) {
    case "en-cours":
      return d.prevus
        ? trn(d.prevus, "Les tests sont mis à l'épreuve : {essayes} sur {n} petit défaut.", "Les tests sont mis à l'épreuve : {essayes} sur {n} petits défauts.", { essayes: d.essayes })
        : tr("Les tests vont être mis à l'épreuve…");
    case "coupee":
      return tr("La mise à l'épreuve des tests est arrêtée.");
    case "absente":
      return tr("Tests pas mis à l'épreuve : {raison}", { raison: d.raison });
    case "finie":
      return rates
        ? trn(rates, "Les tests laissent passer {n} petit défaut sur {essayes}.", "Les tests laissent passer {n} petits défauts sur {essayes}.", { essayes: d.essayes })
        : trn(
            d.essayes,
            "Les tests attrapent le petit défaut glissé dans les lignes changées.",
            "Les tests attrapent les {n} petits défauts glissés dans les lignes changées.",
          );
  }
}

/** L'humain peut-il demander à éprouver les tests de cette version ? */
export const aEprouver = (v: VersionMontree): boolean =>
  v.tests.etat === "reussis" && (!v.detection || v.detection.etat === "coupee" || v.detection.etat === "absente");

/** Des tests ont disparu, et l'humain ne l'a pas encore accepté. */
export const reculsAVoir = (v: VersionMontree): boolean => v.reculs.length > 0 && !v.reculsVus;

/** Bonne pour l'humain, et tous ses tests passent. */
export const prete = (v: VersionMontree): boolean =>
  v.avis?.choix === "bon" && v.tests.etat === "reussis" && !reculsAVoir(v);

/** Ce que les tests ont perdu, une ligne par test ou par vérification. */
export const direReculs = (v: VersionMontree): { fichier: string; quoi: string; ligne: string }[] =>
  v.reculs.flatMap(({ fichier, tests, ecartes, verifications }) => [
    ...tests.map((ligne) => ({ fichier, quoi: tr("Test retiré"), ligne })),
    ...ecartes.map((ligne) => ({ fichier, quoi: tr("Test mis de côté"), ligne })),
    ...verifications.map((ligne) => ({ fichier, quoi: tr("Vérification retirée ou changée"), ligne })),
  ]);

/** Le temps qu'ils ont pris ; `null` : moins d'une seconde, ou inconnu. */
const duree = ({ tests }: VersionMontree): string | null => ((tests.duree ?? 0) < 1 ? null : direDuree(tests.duree!));

function direReussis(v: VersionMontree): string {
  const temps = duree(v);
  if (prete(v))
    return temps === null
      ? tr("Prête à commiter : tu l'as trouvée bonne, ses tests ont réussi.")
      : tr("Prête à commiter : tu l'as trouvée bonne, ses tests ont réussi en {temps}.", { temps });
  return temps === null ? tr("Les tests complets ont réussi.") : tr("Les tests complets ont réussi en {temps}.", { temps });
}

function direEchoues(v: VersionMontree): string {
  const [temps, nom] = [duree(v), v.nom];
  return temps === null
    ? tr("Les tests complets ont échoué. {nom} est prévenu.", { nom })
    : tr("Les tests complets ont échoué en {temps}. {nom} est prévenu.", { temps, nom });
}

/** L'humain doit-il encore garder une de ses variantes ? */
export const aChoisir = (v: VersionMontree | undefined): boolean => !!v && v.variantes.length > 0 && !v.avis;

/** La page à montrer pour cette version : la variante regardée, sinon celle
 * qui est gardée, sinon la première. */
export function cheminDe(v: VersionMontree | undefined, regardee: string | null): string {
  const l = v?.variantes;
  const x = l?.find((x) => x.id === regardee) ?? l?.find((x) => x.choisie) ?? l?.[0];
  return x?.chemin ?? "/";
}

/** Où en sont ses tests, en une phrase ; `null` : le projet n'en veut pas. */
export function direTests(v: VersionMontree): string | null {
  const { etat, raison } = v.tests;
  switch (etat) {
    case "apres-avis":
      return tr("Les tests complets partiront quand tu l'auras trouvée bonne.");
    case "accord":
      return tr("Les tests complets attendent ton accord : ils tournent sur ton PC.");
    case "en-cours":
      return tr("Les tests complets tournent sur une copie du code. Donne ton avis sans les attendre.");
    case "reussis":
      return direReussis(v);
    case "echoues":
      return direEchoues(v);
    case "coupes":
      return tr("Tests arrêtés. {raison}", { raison });
    case "absents":
      return raison ? tr("Pas de tests complets : {raison}", { raison }) : null;
  }
}

/** Ce que l'humain en a dit. */
export function direAvis(v: VersionMontree): string {
  if (!v.avis) return tr("Sans avis");
  const gardee = v.variantes.find((x) => x.choisie);
  if (gardee) return tr("Gardée : {nom}", { nom: gardee.nom });
  return { bon: tr("Bonne"), changer: tr("À changer"), annuler: tr("Annulée") }[v.avis.choix];
}

/** L'état des tests en un mot, dans la liste ; `null` : rien à dire. */
export function motTests(v: VersionMontree): string | null {
  const mots: Record<EtatTests, string | null> = {
    "apres-avis": null,
    accord: null,
    "en-cours": tr("tests en cours"),
    reussis: tr("tests réussis"),
    echoues: tr("tests échoués"),
    coupes: tr("tests arrêtés"),
    absents: null,
  };
  return mots[v.tests.etat];
}

/** Le bouton qui lance ses tests ; `null` : il n'y a rien à lancer. Seule la
 * dernière se teste, le code des autres a changé. */
export function boutonTests(v: VersionMontree): string | null {
  if (v.avis && v.avis.choix !== "bon") return null;
  switch (v.tests.etat) {
    case "accord":
    case "apres-avis":
      return tr("Lancer les tests");
    case "echoues":
    case "coupes":
      return tr("Relancer les tests");
    case "absents":
      return v.tests.raison ? tr("Lancer les tests") : null;
    default:
      return null;
  }
}

/** La version à laquelle comparer `v` : la dernière que l'humain a trouvée
 * bonne avant elle, sinon celle d'avant. Sans image, il n'y a rien à voir. */
export function avant(versions: VersionMontree[], v: VersionMontree): VersionMontree | null {
  const plusVieilles = versions.slice(versions.findIndex((x) => x.id === v.id) + 1).filter((x) => x.image);
  return plusVieilles.find((x) => x.avis?.choix === "bon") ?? plusVieilles[0] ?? null;
}
