// Les routes des demandes de fusion (docs/code.md § 7).

import type { Paire } from "./code";
import { routesCode, routesDe } from "./codeApi";
import type { Demande, Detail, EtatGithub, FichierDemande, Methode, Relecture } from "./github";

export type Verdict = "commenter" | "approuver" | "changements";

const connexion = <T>(methode: string, corps: object = {}) =>
  routesDe("/api/github").appeler<T>(methode, "/connexion", {}, corps);

export function githubApi(projet: string) {
  const { appeler } = routesCode(projet, "code/github");
  const dans = (d: { proprietaire: string; nom: string }) => {
    const depot = `/${encodeURIComponent(d.proprietaire)}/${encodeURIComponent(d.nom)}`;
    const lire = <T>(route: string, q = {}) => appeler<T>("GET", depot + route, q);
    const faire = <T = void>(route: string, corps: object = {}) => appeler<T>("POST", depot + route, {}, corps);
    const fil = (id: string) => `/fils/${encodeURIComponent(id)}`;
    return {
      bases: () => lire<string[]>("/bases"),
      demandes: (fermees: boolean) => lire<Demande[]>("/demandes", { fermees }),
      ouvrir: (d: { titre: string; corps: string; de: string; vers: string; brouillon: boolean }) => faire<Demande>("/demandes", d),
      detail: (n: number) => lire<Detail>(`/demandes/${n}`),
      paire: (n: number, f: FichierDemande, base: string, tete: string) =>
        lire<Paire>(`/demandes/${n}/fichier`, { chemin: f.chemin, de: f.de ?? undefined, base, tete }),
      /** La fin utile du journal d'un test. */
      journal: (test: number) =>
        appeler<Blob>("GET", `${depot}/tests/${test}/journal`, {}, undefined, true).then((b) => b.text()),
      relire: (n: number, verdict: Verdict, texte: string, tete: string, remarques: Relecture["remarques"]) =>
        faire(`/demandes/${n}/relecture`, { verdict, texte, tete, remarques }),
      prete: (n: number) => faire(`/demandes/${n}/prete`),
      mettreAJour: (n: number, tete: string) => faire(`/demandes/${n}/mettre-a-jour`, { tete }),
      fermer: (n: number, fermee: boolean) => faire(`/demandes/${n}/fermer`, { fermee }),
      /** `avis` : la branche est restée, et pourquoi. */
      fusionner: (n: number, methode: Methode, tete: string, effacerBranche: boolean) =>
        faire<{ avis: string | null }>(`/demandes/${n}/fusionner`, { methode, tete, effacerBranche }),
      /** Met le projet sur cette branche ; `aussi` : une autre à lire, sans y aller. */
      branche: (n: number, nom: string, aussi?: string) => faire(`/demandes/${n}/branche`, { nom, aussi }),
      repondre: (id: string, texte: string) => faire(`${fil(id)}/repondre`, { texte }),
      regler: (id: string, regle: boolean) => faire(`${fil(id)}/regler`, { regle }),
    };
  };
  return {
    etat: () => appeler<EtatGithub>("GET", ""),
    dans,
    /** Sans jeton : l'accès que le PC a déjà. */
    relier: (jeton?: string) => connexion<{ compte: string | null }>("POST", { jeton }),
    delier: () => connexion<void>("DELETE"),
  };
}

export type GithubApi = ReturnType<typeof githubApi>;
export type DepotGithub = ReturnType<GithubApi["dans"]>;
