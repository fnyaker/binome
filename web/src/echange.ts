// Sortir un projet, des cartes, des flux ou des rôles dans un fichier, et les
// y reprendre (docs/partage.md).

import { type ProjectInfo, entetes } from "./api";
import type { DuProjet } from "./plugins";
import { region, tr, trn } from "./langues/langue";

/** Un fichier partagé, en octets, au plus : la limite du moteur. */
const MAX_PARTAGE = 32 * 1024 * 1024;

/** Ce qu'un import a donné. */
export interface Importe {
  projet: ProjectInfo;
  elements: number;
  cartes: number;
  reseau: number;
  documents: number;
  flux: number;
  messages: number;
  fichiers: number;
  /** À relire avant d'y travailler. */
  attention: string[];
  /** Laissé de côté, et pourquoi. */
  ecarts: string[];
  /** Ceux dont il se sert, et où ils en sont (docs/plugins.md § 4). */
  plugins: DuProjet[];
}

/** Un objet d'un fichier partagé. */
export interface Objet {
  cle: string;
  genre: "carte" | "canevas" | "flux" | "role";
  nom: string;
  description: string;
  reseau?: string[];
  deja?: "identique" | "nom";
}

/** Ce qu'on met dans un fichier partagé. */
export interface Partage {
  projet?: string;
  modeles?: { niveau: string; id: string }[];
  cartes?: string[];
  flux?: string[];
  roles?: string[];
}

export interface Sorti {
  nom: string;
  contenu: Blob;
  ecarts: string[];
}

/** Un appel du moteur : son refus est une phrase, à montrer telle quelle. */
export async function demander(route: string, init: RequestInit = {}): Promise<Response> {
  const res = await fetch(route, { ...init, headers: { ...init.headers, ...entetes() } }).catch(() => {
    throw new Error(tr("Binome ne répond pas. Réessaie dans un instant."));
  });
  if (!res.ok) throw new Error((await res.text()) || tr("Erreur {status}", { status: res.status }));
  return res;
}

const json = async <T>(route: string, corps: unknown): Promise<T> =>
  (await demander(route, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(corps) })).json() as Promise<T>;

export const echangeApi = {
  /** Sans `plugins` : tous ceux que leur licence permet de donner. */
  exporter: async (projet: string, choix: { fichiers: boolean; conversation: boolean; plugins?: string[] }): Promise<Sorti> => {
    const plugins = choix.plugins ? `&plugins=${choix.plugins.map(encodeURIComponent).join(",")}` : "";
    const r = await demander(
      `/api/projects/${encodeURIComponent(projet)}/export?fichiers=${choix.fichiers}&conversation=${choix.conversation}${plugins}`,
    );
    const nom = /filename\*=UTF-8''(\S+)/.exec(r.headers.get("content-disposition") ?? "")?.[1];
    return {
      nom: nom ? decodeURIComponent(nom) : tr("projet.binome"),
      contenu: await r.blob(),
      ecarts: JSON.parse(decodeURIComponent(r.headers.get("x-binome-ecarts") ?? "[]")) as string[],
    };
  },
  importer: async (fichier: File): Promise<Importe> =>
    (await demander("/api/importer", { method: "POST", headers: { "content-type": "application/octet-stream" }, body: fichier })).json() as Promise<Importe>,
  partager: (p: Partage) => json<unknown>("/api/partage", p),
  /** Sans `garder` : ce que contient le fichier. */
  ouvrir: <T extends { objets: Objet[]; ecarts: string[] } | { poses: string[] }>(d: {
    projet?: string;
    niveau?: "projet" | "commun";
    fichier: unknown;
    garder?: string[];
  }) => json<T>("/api/partage/importer", d),
};

/** Lit un fichier partagé choisi par l'humain. */
export async function lireFichier(f: File): Promise<unknown> {
  if (f.size > MAX_PARTAGE) throw new Error(tr("Ce fichier est trop gros : 32 Mo au plus."));
  const texte = await f.text();
  try {
    return JSON.parse(texte);
  } catch {
    throw new Error(tr("Ce fichier n'a pas été partagé par Binome."));
  }
}

/** Donne un fichier au navigateur, qui l'enregistre. */
export function enregistrer(nom: string, contenu: Blob) {
  const adresse = URL.createObjectURL(contenu);
  const lien = Object.assign(document.createElement("a"), { href: adresse, download: nom });
  lien.click();
  // Le navigateur a besoin de l'adresse le temps de commencer.
  setTimeout(() => URL.revokeObjectURL(adresse), 60_000);
}

/** Écrit et enregistre un fichier partagé. */
export async function partager(nom: string, p: Partage) {
  const v = await echangeApi.partager(p);
  enregistrer(nomFichier(nom), new Blob([JSON.stringify(v, null, 2)], { type: "application/json" }));
}

export const nomFichier = (nom: string): string =>
  `${nom.replace(/[^\p{L}\p{N}' _-]/gu, " ").replace(/\s+/g, " ").trim() || "partage"}.binome.json`;

export function direBilan(i: Importe): string {
  const arrives = [
    i.elements && trn(i.elements, "{n} élément", "{n} éléments"),
    i.documents && trn(i.documents, "{n} document", "{n} documents"),
    i.flux && trn(i.flux, "{n} flux", "{n} flux"),
    i.messages && trn(i.messages, "{n} message", "{n} messages"),
    i.fichiers && trn(i.fichiers, "{n} fichier", "{n} fichiers"),
  ].filter(Boolean);
  return arrives.length === 0 ? tr("Le projet est vide.") : tr("Arrivés : {arrives}.", { arrives: arrives.join(", ") });
}

export const direDeja = (d: Objet["deja"]): string =>
  d === "identique" ? tr("Déjà ici") : d === "nom" ? tr("Ce nom est pris : il en recevra un autre") : "";

const GENRES = { carte: tr("Carte"), canevas: tr("Canevas"), flux: tr("Flux"), role: tr("Rôle") };
export const libelleGenre = (g: Objet["genre"]): string => GENRES[g];

export function direTaille(octets: number): string {
  const mo = octets / (1024 * 1024);
  if (mo < 1) return tr("{ceil} Ko", { ceil: Math.ceil(octets / 1024) });
  return tr("{mo} Mo", { mo: mo.toLocaleString(region(), { maximumFractionDigits: 1 }) });
}
