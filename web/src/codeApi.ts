// Les routes du code et de Git (docs/code.md § 5).

import { localActor, entetes } from "./api";
import type { Base, Changement, Entree, EtatGit, Fichier, Identite, Paire, Proposition, Version } from "./code";
import type { RapportCode } from "./constats";
import type { Copie, MiseAJour } from "./copies";
import type { Reserve } from "./reserves";
import { tr } from "./langues/langue";

/** Un refus du moteur : son texte, tel quel. */
class Refus extends Error {
  constructor(
    texte: string,
    readonly statut: number,
  ) {
    super(texte || tr("Erreur {statut}", { statut }));
  }
}

type Parametres = Record<string, string | number | boolean | undefined>;

/** Les versions qu'une page de la liste montre. */
export const PAGE_VERSIONS = 50;

/** Appelle une route du moteur ; un refus devient une erreur. Un `Blob` part tel
 * quel, le reste en JSON. */
export async function appelerRoute(method: string, adresse: string, corps?: unknown, signal?: AbortSignal): Promise<Response> {
  const octets = corps instanceof Blob;
  const res = await fetch(adresse, {
    method,
    headers: { "content-type": octets ? "application/octet-stream" : "application/json", ...entetes() },
    body: corps === undefined || octets ? corps : JSON.stringify(corps),
    signal,
  }).catch(() => {
    throw new Error(tr("Binome ne répond pas. Réessaie dans un instant."));
  });
  if (!res.ok) throw new Refus(await res.text(), res.status);
  return res;
}

/** De quoi appeler ces routes, ou celles d'un autre `sujet` du projet ;
 * `adresse` : pour un lecteur qui les lit lui-même. */
export function routesCode(projet: string, sujet = "code") {
  return routesDe(`/api/projects/${encodeURIComponent(projet)}/${sujet}`);
}

/** Comme `routesCode`, sous une autre racine. */
export function routesDe(racine: string) {
  const adresse = (route: string, q: Parametres = {}) => {
    const donnes = Object.entries(q).flatMap(([k, v]) => (v === undefined ? [] : [[k, String(v)]]));
    return racine + route + (donnes.length > 0 ? `?${new URLSearchParams(donnes)}` : "");
  };
  const appeler = async <T>(method: string, route: string, q: Parametres = {}, corps?: unknown, entier = false): Promise<T> => {
    const res = await appelerRoute(method, adresse(route, q), corps);
    if (entier) return (await res.blob()) as T;
    const texte = await res.text();
    return (texte ? JSON.parse(texte) : undefined) as T;
  };
  return { adresse, appeler };
}

export function codeApi(projet: string) {
  const { appeler } = routesCode(projet);
  const nom = () => localActor().name;
  const lire = <T>(route: string, q?: Parametres) => appeler<T>("GET", route, q);
  const faire = <T>(route: string, corps: object) => appeler<T>("POST", route, {}, corps);
  const laCopie = (id: string) => `/copies/${encodeURIComponent(id)}`;
  return {
    dossier: (chemin: string) => lire<{ entrees: Entree[]; tronque: boolean }>("/dossier", { chemin }),
    fichier: (chemin: string) => lire<Fichier>("/fichier", { chemin }),
    /** Les octets d'une image du projet. */
    image: (chemin: string) => appeler<Blob>("GET", "/image", { chemin }, undefined, true),
    ecrire: (chemin: string, texte: string, base: Base | null) =>
      appeler<{ empreinte: string }>("PUT", "/fichier", {}, { chemin, texte, base, nom: nom() }),
    renommer: (de: string, vers: string) => faire<void>("/renommer", { de, vers, nom: nom() }),
    supprimer: (chemin: string) => appeler<void>("DELETE", "/fichier", { chemin, nom: nom() }),
    chercher: (q: string, casse: boolean) =>
      lire<{ noms: string[]; lignes: { chemin: string; ligne: number; texte: string }[]; tronque: boolean }>("/chercher", {
        q,
        casse,
      }),
    versions: (f: { chemin?: string; avant?: number }) =>
      lire<Version[]>("/versions", { limite: PAGE_VERSIONS, chemin: f.chemin, avant: f.avant }),
    paireVersion: (id: number, chemin: string) => lire<Paire>(`/versions/${id}/fichier`, { chemin }),
    /** Remet l'avant de ces fichiers ; `null` : de tous. */
    annuler: (id: number, chemins: string[] | null) =>
      faire<{ faits: string[]; refuses: { chemin: string; raison: string }[] }>(`/versions/${id}/annuler`, {
        chemins,
        nom: nom(),
      }),
    reserves: () => lire<Reserve[]>("/reserves"),
    /** Rend aux autres agents ce que celui-ci avait réservé. */
    liberer: (agent: string, chemin: string) => appeler<void>("DELETE", "/reserves", { agent, chemin }),
    copies: () => lire<Copie[]>("/copies"),
    paireCopie: (copie: string, chemin: string) => lire<Paire>(`${laCopie(copie)}/fichier`, { chemin }),
    /** `chemins` nul : tout ; `sceau` : l'état qu'on a sous les yeux. */
    reprendreCopie: (copie: string, chemins: string[] | null, sceau: string) =>
      faire<string[]>(`${laCopie(copie)}/reprendre`, { chemins, sceau }),
    mettreAJourCopie: (copie: string) => faire<MiseAJour>(`${laCopie(copie)}/mettre-a-jour`, {}),
    effacerCopie: (copie: string) => appeler<void>("DELETE", laCopie(copie)),
    propositions: () => lire<Proposition[]>("/propositions"),
    proposer: (p: { chemin: string; base: Base | null; texte: string; commentaire: string; agent: string }) =>
      faire<Proposition>("/propositions", { ...p, nom: nom() }),
    retirer: (id: number) => appeler<void>("DELETE", `/propositions/${id}`),
    /** Ce qu'un serveur de langage trouve dans le fichier enregistré. */
    diagnostics: (chemin: string) => lire<RapportCode>("/diagnostics", { chemin }),
    git: () => lire<EtatGit>("/git"),
    paireGit: (chemin: string) => lire<Paire>("/git/fichier", { chemin }),
    commit: (id: string) => lire<{ message: string; fichiers: Changement[] }>(`/git/commits/${id}`),
    paireCommit: (id: string, chemin: string) => lire<Paire>(`/git/commits/${id}/fichier`, { chemin }),
    creerDepot: () => faire<EtatGit>("/git/depot", {}),
    branche: (nomBranche: string, creer: boolean) => faire<EtatGit>("/git/branche", { nom: nomBranche, creer }),
    commiter: (message: string, chemins: string[], identite?: Identite & { projet: boolean }) =>
      faire<EtatGit>("/git/commit", { message, chemins, identite }),
    pousser: (adresse?: string) => faire<EtatGit>("/git/pousser", { adresse }),
    /** `regarder` : compte ce qui est neuf, sans faire avancer la branche. */
    recuperer: (regarder: boolean) => faire<{ etat: EtatGit; neufs: number }>("/git/recuperer", { regarder }),
  };
}

export type CodeApi = ReturnType<typeof codeApi>;

/** Un fichier réécrit entre chaque essai : au bout de trois, l'humain décide. */
const ESSAIS = 3;

/** Le fichier demandé n'existe pas, ou plus. */
export const introuvable = (e: unknown): boolean => e instanceof Refus && e.statut === 404;

/** L'accès à GitHub manque, ou ne vaut plus : il se relie à nouveau. */
export const aRelier = (e: unknown): boolean => e instanceof Refus && e.statut === 424;

/** Le nom voulu est déjà pris. */
export const dejaPris = (e: unknown): boolean => e instanceof Refus && e.statut === 409;

/** Le disque que joint un refus 409, s'il en joint un. */
function dispute(e: unknown): { disque: Fichier; fusion: { texte: string; conflits: number } } | null {
  if (!(e instanceof Refus) || e.statut !== 409) return null;
  try {
    const d = JSON.parse(e.message);
    return d.disque && d.fusion ? d : null;
  } catch {
    return null;
  }
}

/** Enregistre un texte parti de `base`. Le fichier a changé entre-temps : la
 * fusion s'enregistre si elle va de soi, sinon le disque revient pour que
 * l'humain choisisse. Rend le fichier tel qu'il est à présent. */
export async function enregistrer(
  c: CodeApi,
  chemin: string,
  texte: string,
  base: Base | null,
): Promise<{ fichier: Fichier } | { conflit: Fichier }> {
  for (let essai = 1; ; essai++) {
    try {
      await c.ecrire(chemin, texte, base);
      return { fichier: await c.fichier(chemin) };
    } catch (e) {
      const d = dispute(e);
      if (!d) throw e;
      // Une création n'a rien à fusionner : deux fichiers différents se disputent un nom.
      if (!base || d.fusion.conflits > 0 || essai === ESSAIS) return { conflit: d.disque };
      texte = d.fusion.texte;
      base = { texte: d.disque.texte ?? "", empreinte: d.disque.empreinte };
    }
  }
}
