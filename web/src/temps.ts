// La ligne du temps (docs/reperes.md § 5), sans la page : les routes du moteur,
// les marques de la barre, et une seule demande à la fois pendant qu'on glisse.

import { localActor } from "./api";
import { routesCode } from "./codeApi";
import type { NomIcone } from "./components/Icone";
import { iconeModele } from "./modeles";
import type { Versions } from "./sync";
import { tr, trn } from "./langues/langue";

/** Une modification du journal. */
export interface Moment {
  id: number;
  quand: string;
  auteurId: string;
  auteur: string;
  sorte: "human" | "agent" | "system";
  resume: string;
  elements: string[];
}

export interface PageMoments {
  /** Du plus ancien au plus récent. */
  moments: Moment[];
  /** De quoi demander la page d'avant ; `null` : rien de plus ancien. */
  avant: number | null;
  /** Des moments plus anciens existent, mais leur contenu n'est plus gardé. */
  perdus: boolean;
  /** Ce que le moteur a reçu du navigateur qui demande, en opérations. */
  recus?: number | null;
}

export interface ElementPasse {
  id: string;
  genre: string;
  x: number;
  y: number;
  w: number;
  h: number;
  texte: string;
  cible: string | null;
  modele: string | null;
  marque: "neuf" | "change" | "parti" | null;
}

export interface VuePassee {
  /** Le nom du canevas ; `null` : il n'existait pas encore. */
  canevas: string | null;
  elements: ElementPasse[];
  /** Combien d'éléments ne sont pas dans la réponse. */
  reste: number;
}

export function tempsApi(projet: string) {
  const { appeler } = routesCode(projet, "moments");
  return {
    /** `pair` : qui demande, pour savoir ce que le moteur a reçu de lui. */
    page: (canevas: string, avant?: number, pair?: string) => appeler<PageMoments>("GET", "", { canevas, avant, pair }),
    vue: (moment: number, canevas: string) => appeler<VuePassee>("GET", `/${moment}`, { canevas }),
    reprendre: (moment: number, canevas: string) =>
      appeler<{ elements: string[] } & Versions>("POST", `/${moment}/reprendre`, {}, { canevas, nom: localActor().name }),
  };
}

export type TempsApi = ReturnType<typeof tempsApi>;

/** Des pages sans rien de ce canevas se suivent parfois : on n'en demande pas plus d'un coup. */
const PAGES = 5;

/** La page d'avant qui montre quelque chose, ou la dernière demandée. */
export async function remonter(lire: (avant?: number) => Promise<PageMoments>, avant?: number): Promise<PageMoments> {
  let page = await lire(avant);
  for (let n = 1; n < PAGES && page.moments.length === 0 && page.avant !== null; n++) page = await lire(page.avant);
  return page;
}

/** Le temps que le moteur reçoive un geste, et combien de fois on redemande. */
const ATTENTE_MS = 150;
const ESSAIS = 20;

/** Relit la page jusqu'à ce que le moteur ait reçu ce qu'on vient d'écrire :
 * un geste part par une autre voie que la demande, et peut arriver après elle. */
export async function aJour(
  lire: () => Promise<PageMoments>,
  ecrits: () => number,
  pause: () => Promise<unknown> = () => new Promise((ok) => setTimeout(ok, ATTENTE_MS)),
): Promise<PageMoments> {
  let page = await lire();
  for (let n = 1; n < ESSAIS && (page.recus ?? Infinity) < ecrits(); n++) {
    await pause();
    page = await lire();
  }
  return page;
}

/** Le dernier moment connu a pu continuer (une frappe, un glissement) : il se
 * remplace. La même liste, si rien n'a bougé. */
export function prolonger(connus: Moment[], lus: Moment[]): Moment[] {
  const dernier = connus.at(-1);
  const suite = lus.find((m) => m.id === dernier?.id);
  return !suite || suite.quand === dernier!.quand ? connus : [...connus.slice(0, -1), suite];
}

/** Combien de moments sont arrivés après le dernier connu. */
export const arrives = (connus: Moment[], lus: Moment[]): number => {
  const dernier = connus.at(-1)?.id ?? 0;
  return lus.filter((m) => m.id > dernier).length;
};

/** Les moments connus, complétés par les récents : une modification qui continue garde son id. */
export function reunir(connus: Moment[], lus: Moment[]): Moment[] {
  if (lus.length === 0) return connus;
  return [...connus.filter((m) => m.id < lus[0].id), ...lus];
}

/** Les marques de la barre, un tracé par auteur : de 0 à `n` - 1 en largeur. */
export function marques(moments: Moment[]): { auteurId: string; trace: string }[] {
  const traces = new Map<string, string>();
  moments.forEach((m, i) => traces.set(m.auteurId, `${traces.get(m.auteurId) ?? ""}M${i} 0V1`));
  return [...traces].map(([auteurId, trace]) => ({ auteurId, trace }));
}

/** Les trois vitesses de la lecture, et le temps passé sur un moment. */
export const VITESSES = [
  { nom: "×1", ms: 1200 },
  { nom: "×2", ms: 600 },
  { nom: "×4", ms: 300 },
] as const;

export const MARQUES = { neuf: tr("Ajouté"), change: tr("Changé"), parti: tr("Parti") } as const;

/** Ce qui change à ce moment, en mots. */
export function phraseVue(v: VuePassee): string {
  if (v.canevas === null) return tr("Ce canevas n'existait pas encore.");
  if (v.elements.length === 0) return tr("Le canevas était vide.");
  const n = (marque: ElementPasse["marque"]) => v.elements.filter((e) => e.marque === marque).length;
  const [neufs, changes, partis] = [n("neuf"), n("change"), n("parti")];
  return [
    neufs > 0 && trn(neufs, "{n} ajouté", "{n} ajoutés"),
    changes > 0 && trn(changes, "{n} changé", "{n} changés"),
    partis > 0 && trn(partis, "{n} parti", "{n} partis"),
    v.reste > 0 && trn(v.reste, "{n} élément de plus, non montré", "{n} éléments de plus, non montrés"),
  ]
    .filter(Boolean)
    .join(" · ");
}

export function iconePassee(e: Pick<ElementPasse, "genre" | "modele">): NomIcone {
  if (e.genre === "portal") return "sousCanevas";
  if (e.genre === "cadre") return "cadre";
  if (e.genre !== "carte") return "note";
  return e.modele ? iconeModele({ id: e.modele, niveau: "livre", canevas: false }) : "carte";
}

/** Combien de moments relus restent sous la main. */
const GARDES = 60;

/** Une seule demande à la fois : pendant qu'on glisse, celle qui finit laisse la
 * place au dernier moment voulu, sans passer par ceux d'entre-deux. */
export function creerSuiveur<T>(d: { lire: (id: number) => Promise<T>; montrer: (id: number, v: T) => void; echec: (id: number, e: Error) => void }) {
  const lus = new Map<number, T>();
  let voulu: number | null = null;
  let enCours: number | null = null;
  /** Oublié pendant qu'il se lit : la réponse qui vient est déjà vieille. */
  let perime: boolean | undefined;
  const lancer = (id: number) => {
    enCours = id;
    perime = false;
    d.lire(id)
      .then(
        (v) => {
          if (voulu === null || perime) return;
          lus.set(id, v);
          if (lus.size > GARDES) lus.delete(lus.keys().next().value!);
          // Celui d'entre-deux se montre au passage, sauf si le bon l'est déjà.
          if (voulu === id || !lus.has(voulu)) d.montrer(id, v);
        },
        (e: Error) => void (voulu === id && d.echec(id, e)),
      )
      .finally(() => {
        enCours = null;
        if (voulu !== null && (voulu !== id || perime) && !lus.has(voulu)) lancer(voulu);
      });
  };
  return {
    aller(id: number) {
      voulu = id;
      const v = lus.get(id);
      if (v !== undefined) d.montrer(id, v);
      else if (enCours === null) lancer(id);
    },
    /** Ce moment a continué depuis : il se relira. */
    oublier(id: number) {
      lus.delete(id);
      if (enCours === id) perime = true;
    },
    arreter() {
      voulu = null;
      lus.clear();
    },
  };
}
