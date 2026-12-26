// Les réponses d'un formulaire PDF pas encore enregistrées (docs/fichier.md
// § 1) : ce navigateur les garde, comme les brouillons de la carte Code.

/** Les valeurs de pdf.js, par id de champ. */
export type Reponses = Record<string, Record<string, unknown>>;
export interface Formulaire {
  /** L'empreinte du PDF rempli. */
  base: string;
  reponses: Reponses;
}

const cle = (projet: string, chemin: string) => `binome.formulaire.${projet}.${chemin}`;

export function formulaireGarde(projet: string, chemin: string): Formulaire | null {
  try {
    const f = JSON.parse(localStorage.getItem(cle(projet, chemin))!) as Formulaire | null;
    return typeof f?.base === "string" && f.reponses ? f : null;
  } catch {
    return null;
  }
}

/** Rend faux si le navigateur n'a pas pu garder. */
export function garderFormulaire(projet: string, chemin: string, f: Formulaire | null): boolean {
  try {
    if (f) localStorage.setItem(cle(projet, chemin), JSON.stringify(f));
    else localStorage.removeItem(cle(projet, chemin));
    return true;
  } catch {
    return false;
  }
}

/** Les réponses qui ont encore leur champ dans le PDF ouvert. */
export const reposables = (r: Reponses, champs: string[]): Reponses =>
  Object.fromEntries(Object.entries(r).filter(([id]) => champs.includes(id)));
