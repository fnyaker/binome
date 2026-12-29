// Les routes de la carte Image et de ses modèles (docs/images.md § 5).

import { localActor } from "./api";
import { appelerRoute, routesCode } from "./codeApi";
import type { Format, ModeleImage, ModelePret, Operation, Taille, Travail, Zone } from "./image";

export interface Enregistree {
  chemin: string;
  empreinte: string;
  largeur: number;
  hauteur: number;
}

export function imageApi(projet: string) {
  const { adresse, appeler } = routesCode(projet, "images");
  const faire = <T>(route: string, corps: object) => appeler<T>("POST", route, {}, corps);
  return {
    /** L'image retouchée, en petit, et sa vraie taille. */
    apercu: async (chemin: string, operations: Operation[], cote: number): Promise<{ image: Blob; taille: Taille | null }> => {
      const res = await appelerRoute("POST", adresse("/apercu"), { chemin, operations, cote });
      const [w, h] = ["largeur", "hauteur"].map((n) => Number(res.headers.get(`x-image-${n}`)));
      return { image: await res.blob(), taille: w && h ? { w, h } : null };
    },
    /** `vers` vide : un nom libre à côté ; `base` : l'empreinte du fichier remplacé. */
    enregistrer: (e: { chemin: string; operations: Operation[]; vers: string; base?: string; qualite?: number }) =>
      faire<Enregistree>("/enregistrer", { ...e, nom: localActor().name }),
    creer: (c: { modele: string; description: string; format: Format; transparent?: boolean; carte: string }) => faire<Travail>("/creer", c),
    modifier: (m: { modele: string; chemin: string; description: string; zone?: Zone; carte: string }) => faire<Travail>("/modifier", m),
    script: (s: { chemin: string; langage: "sh" | "python"; script: string; carte: string }) => faire<Travail>("/script", s),
    travaux: async () => (await appeler<{ travaux: Travail[] }>("GET", "/travaux")).travaux,
    /** Arrête un travail en cours, ou oublie un travail fini. */
    arreter: (id: string) => appeler<void>("DELETE", `/travaux/${encodeURIComponent(id)}`),
  };
}
export type ImageApi = ReturnType<typeof imageApi>;

const cle = (id: string) => `/api/images/modeles/${encodeURIComponent(id)}/cle`;

export const modelesImage = {
  liste: async () => ((await (await appelerRoute("GET", "/api/images/modeles")).json()) as { modeles: ModelePret[] }).modeles,
  garderCle: async (id: string, valeur: string) => void (await appelerRoute("PUT", cle(id), { valeur })),
  retirerCle: async (id: string) => void (await appelerRoute("DELETE", cle(id))),
  /** Les modèles que connaît le serveur, sans rien créer ; `valeur` vide : la clé gardée. */
  essayer: async (modele: ModeleImage, valeur: string, signal?: AbortSignal) => {
    const res = await appelerRoute("POST", "/api/images/essai", { modele, ...(valeur && { cle: valeur }) }, signal);
    return ((await res.json()) as { modeles: string[] }).modeles;
  },
};

/** Événement de la fenêtre : les modèles d'images ou leurs clés ont changé. */
export const MODELES_CHANGES = "binome:modeles-image";
