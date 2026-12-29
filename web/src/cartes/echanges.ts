// Les échanges entre cartes vus de l'interface (docs/echanges.md) : les sujets
// déjà utilisés dans le projet, et les cartes reliées à une carte.

import { tr } from "../langues/langue";

export interface ElementEchange {
  kind: string;
  text?: string;
  canvas: string;
  manifeste?: unknown;
}

/** Un sujet du projet et les titres des cartes qui s'en servent. */
export interface SujetProjet {
  sujet: string;
  /** Le type d'échange déclaré ; vide sans type. */
  type: string;
  publie: string[];
  ecoute: string[];
}

export interface Lien {
  sujet: string;
  type: string;
  sens: "publie" | "ecoute" | "partage";
  /** Les titres des cartes au bout. */
  cartes: string[];
}

/** `sujet → type` d'une liste de sujets ou d'un objet sujet → type ou schéma. */
export function declares(el: ElementEchange | undefined, cle: "publie" | "ecoute"): Map<string, string> {
  if (el?.kind !== "carte") return new Map();
  const v = (el.manifeste as Record<string, unknown> | undefined)?.[cle];
  if (Array.isArray(v)) return new Map(v.filter((s) => typeof s === "string").map((s) => [s, ""]));
  return new Map(Object.entries(Object(v)).map(([s, t]) => [s, typeof t === "string" ? t : ""]));
}

const titre = (el: ElementEchange) => el.text?.trim() || tr("Sans titre");

export function sujetsDuProjet(elements: Record<string, ElementEchange>): SujetProjet[] {
  const sujets = new Map<string, SujetProjet>();
  for (const el of Object.values(elements)) {
    for (const sens of ["publie", "ecoute"] as const) {
      for (const [sujet, type] of declares(el, sens)) {
        const s = sujets.get(sujet) ?? { sujet, type: "", publie: [], ecoute: [] };
        s.type ||= type;
        s[sens].push(titre(el));
        sujets.set(sujet, s);
      }
    }
  }
  // Stryker disable next-line EqualityOperator: chaque sujet n'y est qu'une fois
  return [...sujets.values()].sort((a, b) => (a.sujet < b.sujet ? -1 : 1));
}

/** Un sujet en une ligne, pour en choisir un : « table · publié par Brochage ». */
export function libelleSujet(s: SujetProjet): string {
  const qui = s.publie.length > 0 ? tr("publié par {publie}", { publie: s.publie.join(", ") }) : tr("écouté par {ecoute}", { ecoute: s.ecoute.join(", ") });
  return s.type ? `${s.type} · ${qui}` : qui;
}

/** Les échanges d'une carte : ce qu'elle publie d'abord. */
export function liensDe(elements: Record<string, ElementEchange>, id: string): Lien[] {
  const moi = elements[id];
  const publie = declares(moi, "publie");
  const ecoute = declares(moi, "ecoute");
  return [...new Set([...publie.keys(), ...ecoute.keys()])].map((sujet) => {
    // Sans « projet/ », un événement reste dans le canevas de la carte.
    const autres = Object.entries(elements).filter(
      ([autre, el]) => autre !== id && (sujet.startsWith("projet/") || el.canvas === moi.canvas),
    );
    const auBout = autres.filter(
      ([, el]) =>
        (publie.has(sujet) && declares(el, "ecoute").has(sujet)) ||
        (ecoute.has(sujet) && declares(el, "publie").has(sujet)),
    );
    return {
      sujet,
      type: publie.get(sujet) || ecoute.get(sujet) || "",
      sens: !ecoute.has(sujet) ? "publie" : publie.has(sujet) ? "partage" : "ecoute",
      cartes: auBout.map(([, el]) => titre(el)),
    };
  });
}

/** Un échange en mots. */
export function dire(l: Lien): string {
  const cartes = l.cartes.join(", ");
  if (l.sens === "publie") return cartes ? tr("Envoie à {cartes}", { cartes }) : tr("Envoie, mais aucune carte n'écoute encore");
  if (l.sens === "ecoute") return cartes ? tr("Reçoit de {cartes}", { cartes }) : tr("Attend : aucune carte ne publie encore");
  return cartes ? tr("Partage avec {cartes}", { cartes }) : tr("Partagé, mais aucune autre carte ne s'en sert encore");
}
