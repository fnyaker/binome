// Les routes des méthodes du projet (docs/methodes.md § 7).

import { dejaPris, introuvable, routesCode } from "./codeApi";
import { type BrouillonMethode, type EtatMethodes, type MethodeEntiere, type SaisieMethode, type SourceMethode, type VersionMethode, versSaisie } from "./methodes";

export function methodesApi(projet: string) {
  const { appeler } = routesCode(projet, "methodes");
  const une = (source: SourceMethode, nom: string) => `/${source}/${encodeURIComponent(nom)}`;
  const version = (source: SourceMethode, nom: string, id: string) => `${une(source, nom)}/versions/${encodeURIComponent(id)}`;
  const faire = <T>(route: string, corps: object) => appeler<T>("POST", route, {}, corps);
  return {
    etat: () => appeler<EtatMethodes>("GET", ""),
    lire: (source: SourceMethode, nom: string) => appeler<MethodeEntiere>("GET", une(source, nom)),
    ecrire: (source: SourceMethode, nom: string, s: SaisieMethode) => appeler<MethodeEntiere>("PUT", une(source, nom), {}, s),
    /** Rend de quoi la remettre. */
    retirer: (source: SourceMethode, nom: string) => appeler<{ version: VersionMethode }>("DELETE", une(source, nom)),
    couper: (source: SourceMethode, nom: string, coupee: boolean) => faire<EtatMethodes>(`${une(source, nom)}/coupee`, { coupee }),
    /** `empreinte` : celle qu'on vient de lire. */
    accepter: (source: SourceMethode, nom: string, empreinte: string) => faire<MethodeEntiere>(`${une(source, nom)}/accepter`, { empreinte }),
    copier: (source: SourceMethode, nom: string, vers: SourceMethode) => faire<MethodeEntiere>(`${une(source, nom)}/copier`, { vers }),
    /** Un des fichiers à côté de SKILL.md ; refusé s'il n'est pas du texte. */
    fichier: (source: SourceMethode, nom: string, chemin: string) => appeler<{ texte: string }>("GET", `${une(source, nom)}/fichier`, { chemin }),
    version: (source: SourceMethode, nom: string, id: string) => appeler<{ texte: string }>("GET", version(source, nom, id)),
    remettre: (source: SourceMethode, nom: string, id: string) => faire<MethodeEntiere>(`${version(source, nom, id)}/remettre`, {}),
  };
}

export type MethodesApi = ReturnType<typeof methodesApi>;

/** Enregistre ce qu'on a écrit. Une livrée ne s'écrit pas : sa copie, dossier
 * entier, va d'abord dans le projet. Si la méthode a changé depuis qu'on l'a
 * lue, rien ne s'écrit et celle d'à présent revient (`null` : retirée). */
export async function enregistrerMethode(
  api: MethodesApi,
  b: BrouillonMethode,
): Promise<{ methode: MethodeEntiere } | { conflit: MethodeEntiere | null }> {
  const livree = b.source === "livree";
  const dans = livree ? "projet" : b.source;
  try {
    const empreinte = livree ? (await api.copier("livree", b.nom, "projet")).empreinte : b.empreinte;
    return { methode: await api.ecrire(dans, b.nom, { ...versSaisie(b), empreinte }) };
  } catch (e) {
    if (!dejaPris(e)) throw e;
  }
  try {
    return { conflit: await api.lire(dans, b.nom) };
  } catch (e) {
    if (!introuvable(e)) throw e;
    return { conflit: null };
  }
}
