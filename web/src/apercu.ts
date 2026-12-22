// Les recettes du projet et la carte Aperçu vues de l'interface
// (docs/apercu.md) : ce qui se calcule sans la page.

export type EtatExecution = "preparation" | "en-cours" | "prete" | "reussie" | "echouee" | "arretee" | "trop-longue";

/** La dernière exécution d'une recette, telle que le moteur l'envoie. */
export interface Execution {
  id: string;
  recette: string;
  commande: string;
  serveur: boolean;
  /** L'agent qui l'a lancée ; `null` : l'humain. */
  agent: string | null;
  etat: EtatExecution;
  code: number | null;
  /** En secondes. */
  duree: number;
  /** Ce qu'il faut retenir de la sortie, une fois finie. */
  resume: string | null;
  /** L'id de la version montrée, qui peut être plus ancienne. */
  montree: string | null;
}

export interface Recette {
  commande: string;
  description?: string;
  serveur?: boolean;
}

/** La réponse de `GET …/recettes`. */
export interface TableauRecettes {
  recettes: Record<string, Recette>;
  erreur: string | null;
  /** D'après les fichiers du projet, tant qu'il n'a pas de recettes. */
  proposees: Record<string, Recette> | null;
  executions: Execution[];
  adresses: Record<string, string>;
}

/** Les tailles d'écran, les mêmes que l'outil `capturer_apercu`. */
export const TAILLES = [
  { id: "pc", libelle: "Ordinateur", largeur: 1280, hauteur: 800 },
  { id: "tablette", libelle: "Tablette", largeur: 820, hauteur: 1180 },
  { id: "telephone", libelle: "Téléphone", largeur: 390, hauteur: 844 },
] as const;

export type Taille = (typeof TAILLES)[number]["id"];

/** La recette que montre une carte Aperçu ; `null` pour une autre carte. */
export function apercuDe(el: { manifeste?: unknown }): string | null {
  const m = el.manifeste as { apercu?: unknown } | null | undefined;
  return typeof m?.apercu === "string" && m.apercu ? m.apercu : null;
}

/** La page et son échelle dans une place de `largeur` par `hauteur` : un
 * téléphone ou une tablette tient en entier, l'ordinateur remplit la place. */
export function cadrer(taille: Taille, largeur: number, hauteur: number) {
  const t = TAILLES.find((t) => t.id === taille)!;
  if (taille === "pc") {
    const echelle = Math.min(1, largeur / t.largeur) || 1;
    return { largeur: Math.max(t.largeur, largeur), hauteur: hauteur / echelle, echelle };
  }
  const echelle = Math.min(1, largeur / t.largeur, hauteur / t.hauteur) || 1;
  return { largeur: t.largeur, hauteur: t.hauteur, echelle };
}

const MOTS: Record<EtatExecution, string> = {
  preparation: "Se prépare",
  "en-cours": "En cours",
  prete: "En marche",
  reussie: "Réussie",
  echouee: "Échouée",
  arretee: "Arrêtée",
  "trop-longue": "Trop longue",
};

/** L'état d'une exécution, en mots. */
export function dire(e: Execution | undefined): string {
  if (!e) return "Pas lancée";
  return e.serveur && e.etat === "en-cours" ? "Démarre" : MOTS[e.etat];
}

export function enCours(e: Execution | undefined): boolean {
  return !!e && ["preparation", "en-cours", "prete"].includes(e.etat);
}

/** L'adresse à montrer, si une version répond. */
export function adresseDe(adresses: Record<string, string>, e: Execution | undefined): string | null {
  return (e?.montree && adresses[e.recette]) || null;
}

/** Lit les recettes sans revenir en arrière : si le WebSocket annonce un état
 * pendant que la réponse arrive, c'est lui le plus récent. */
export function relecture(lister: () => Promise<TableauRecettes>) {
  let annonces = 0;
  let dernieres: Execution[] = [];
  return {
    recevoir(executions: Execution[]) {
      annonces += 1;
      dernieres = executions;
    },
    async lire(): Promise<TableauRecettes> {
      const avant = annonces;
      const t = await lister();
      return annonces === avant ? t : { ...t, executions: dernieres };
    },
  };
}
