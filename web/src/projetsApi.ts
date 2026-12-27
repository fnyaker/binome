// Les routes des modèles de projet (docs/modeles-de-projet.md § 6).

import { type ProjectInfo, sessionToken } from "./api";
import type { Ajout, ModeleProjet, Plan, Recu } from "./projets";

/** Une erreur porte la phrase du moteur, telle quelle. */
async function appeler<T>(method: string, route: string, corps?: unknown): Promise<T> {
  const res = await fetch(`/api/${route}`, {
    method,
    headers: { "content-type": "application/json", "x-binome-token": sessionToken() },
    body: JSON.stringify(corps),
  }).catch(() => {
    throw new Error("Binome ne répond pas. Réessaie dans un instant.");
  });
  const texte = await res.text();
  if (!res.ok) throw new Error(texte || `Erreur ${res.status}`);
  return (texte ? JSON.parse(texte) : undefined) as T;
}

const projet = (id: string, reste: string) => `projects/${encodeURIComponent(id)}/${reste}`;

export const projetsApi = {
  lister: () => appeler<ModeleProjet[]>("GET", "modeles-de-projet"),
  /** Le canevas que ces cases donneraient ; rien n'est écrit. */
  apercu: (modele: string, options: string[]) => appeler<Plan>("POST", "modeles-de-projet/apercu", { modele, options }),
  /** Efface un modèle gardé ; les projets qui en viennent restent. */
  effacer: (id: string) => appeler<void>("DELETE", `modeles-de-projet/${encodeURIComponent(id)}`),
  creer: (name: string, modele: string, options: string[]) => appeler<ProjectInfo>("POST", "projects", { name, modele, options }),
  /** Le modèle du projet et ce qu'il en a reçu ; `null` : parti de rien. */
  recu: (id: string) => appeler<Recu | null>("GET", projet(id, "modele-de-projet")),
  /** `encore` : pose aussi celles que le projet a déjà. */
  ajouter: (id: string, modele: string, options: string[], encore: boolean) =>
    appeler<Ajout>("POST", projet(id, "options"), { modele, options, encore }),
  /** Garde le projet comme modèle ; `etat` : avec les tâches et les lignes des cartes. */
  garder: (id: string, d: { nom: string; description: string; etat: boolean }) =>
    appeler<unknown>("POST", projet(id, "modele-de-projet"), d),
};
