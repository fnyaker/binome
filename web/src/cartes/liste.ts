// Les éléments d'un canevas en liste, pour le téléphone (docs/telephone.md).

import { apercuDe } from "../apercu";
import { type Elements, cachee, cadreDe, estCadre, lecture, membres } from "../cadres";
import { estCode } from "../code";
import { estConnaissances } from "../connaissances";
import { estMethodes } from "../methodes";
import { estRecherche } from "../recherche";
import { estEquipe } from "../equipe";
import { estTournoi } from "../tournoi";
import { estCroquis } from "../croquis";
import { estCarteImage } from "../image";
import type { NomIcone } from "../components/Icone";
import { estFichier } from "../fichier";
import { estCarteFlux } from "../flux/modele";
import { estNavigateur } from "../navigateur";
import { estHublot } from "../hublot/carte";
import { iconeModele } from "../modeles";
import { compter } from "../mots";
import { estTerminal } from "../terminal";
import { estQualite } from "../qualite";
import type { ElementJSON } from "../schema";

export const TYPES: Record<string, string> = { portal: "Sous-canevas", carte: "Carte", note: "Note", cadre: "Cadre" };

/** L'icône d'un élément, la même dans le canevas et dans la liste du téléphone. */
export function iconeDe(e: Pick<ElementJSON, "kind" | "manifeste" | "modele">): NomIcone {
  if (e.kind === "portal") return "sousCanevas";
  if (estCadre(e)) return "cadre";
  if (e.kind !== "carte") return "note";
  if (apercuDe(e)) return "ecran";
  if (estCode(e)) return "code";
  if (estTerminal(e)) return "terminal";
  if (estFichier(e)) return "document";
  if (estConnaissances(e)) return "livre";
  if (estMethodes(e)) return "journal";
  if (estRecherche(e)) return "recherche";
  if (estEquipe(e)) return "equipe";
  if (estTournoi(e)) return "tournoi";
  if (estCroquis(e)) return "crayon";
  if (estCarteImage(e)) return "image";
  if (estCarteFlux(e)) return "flux";
  if (estQualite(e)) return "coche";
  if (estNavigateur(e)) return "reseau";
  if (estHublot(e)) return "hublot";
  return e.modele ? iconeModele({ ...e.modele, canevas: false }) : "carte";
}

function typeDe(e: ElementJSON): string {
  if (apercuDe(e)) return "Aperçu";
  if (estCode(e)) return "Code";
  if (estTerminal(e)) return "Terminal";
  if (estFichier(e)) return "Fichier";
  if (estConnaissances(e)) return "Connaissances";
  if (estMethodes(e)) return "Méthodes";
  if (estRecherche(e)) return "Recherche";
  if (estEquipe(e)) return "Équipe";
  if (estTournoi(e)) return "Tournoi";
  if (estCroquis(e)) return "Croquis";
  if (estCarteImage(e)) return "Image";
  if (estCarteFlux(e)) return "Flux";
  if (estQualite(e)) return "Qualité";
  if (estHublot(e)) return "Hublot";
  return estNavigateur(e) ? "Navigateur" : (TYPES[e.kind] ?? TYPES.note);
}

export interface CarteListee {
  id: string;
  icone: NomIcone;
  titre: string;
  type: string;
  /** Le sous-canevas où elle mène. */
  canevas?: string;
  /** Un cadre : s'il est plié, et combien il contient. */
  cadre?: { plie: boolean; nombre: number };
  /** Dans un cadre de la liste. */
  dedans?: boolean;
}

/** La première ligne d'un texte, telle qu'elle nomme un élément. */
export const titreDe = (e: Pick<ElementJSON, "text">) => e.text.trim().split("\n")[0].trim() || "Sans titre";

/** Dans l'ordre de lecture, cadre par cadre ; `tout` : aussi ce que cachent les
 * cadres pliés. */
export function listeCartes(elements: Elements, canevas: string, tout = false): CarteListee[] {
  const ids = Object.keys(elements).filter((id) => elements[id].canvas === canevas && (tout || !cachee(elements, id)));
  return lecture(elements, ids).map((id) => {
    const e = elements[id];
    return {
      id,
      icone: iconeDe(e),
      titre: titreDe(e),
      type: typeDe(e),
      canevas: e.target,
      cadre: estCadre(e) ? { plie: !!e.plie, nombre: membres(elements, id).length } : undefined,
      dedans: cadreDe(elements, id) ? true : undefined,
    };
  });
}

/** Comment un lecteur d'écran nomme un élément du canevas. */
export function nommer(elements: Elements, id: string): string {
  const e = elements[id];
  const c = cadreDe(elements, id);
  const nom = `${typeDe(e)} : ${titreDe(e)}`;
  if (estCadre(e)) return `${nom}, ${compter(membres(elements, id).length, "élément")}${e.plie ? ", plié" : ""}`;
  return c ? `${nom}, dans le cadre ${titreDe(elements[c])}` : nom;
}

/** La place d'une carte parmi celles qui s'ouvrent en plein écran. */
export function voisines(liste: CarteListee[], id: string) {
  const ids = liste.filter((c) => !c.canevas && !c.cadre).map((c) => c.id);
  const i = ids.indexOf(id);
  if (i < 0) return null;
  return { precedente: ids[i - 1] ?? null, suivante: ids[i + 1] ?? null, rang: i + 1, total: ids.length };
}
