// La part de calcul des modèles de cartes dans l'interface (docs/modeles.md) :
// la vérification des valeurs est au moteur.

import type { ModeleInfo, Parametre } from "./api";
import type { NomIcone } from "./components/Icone";
import { tr } from "./langues/langue";
import { plier } from "./rubriques";
import type { LienModele } from "./schema";

type Valeurs = Record<string, unknown>;

const NIVEAUX: { niveau: ModeleInfo["niveau"]; titre: string }[] = [
  { niveau: "projet", titre: tr("De ce projet") },
  { niveau: "commun", titre: tr("Communs à tous les projets") },
  { niveau: "plugin", titre: tr("Plugin") },
  { niveau: "livre", titre: tr("Livrés avec Binome") },
];

/** Le plugin d'un modèle, d'après son id (`meteo:carte`). */
export const nomPlugin = (id: string): string => id.split(":")[0];

/** Gardé ici par l'humain : il s'efface et se partage ; ni un livré, ni celui d'un plugin. */
export const aToi = (m: Pick<ModeleInfo, "niveau">): boolean => m.niveau === "projet" || m.niveau === "commun";

/** Les modèles par niveau, et par plugin, sans les niveaux vides. */
export function parNiveau<M extends Pick<ModeleInfo, "niveau" | "id">>(modeles: M[]): { titre: string; modeles: M[] }[] {
  return NIVEAUX.flatMap((n) => {
    const siens = modeles.filter((m) => m.niveau === n.niveau);
    if (n.niveau !== "plugin") return [{ titre: n.titre, modeles: siens }];
    const noms = [...new Set(siens.map((m) => nomPlugin(m.id)))].sort();
    return noms.map((nom) => ({ titre: `${n.titre} ${nom}`, modeles: siens.filter((m) => nomPlugin(m.id) === nom) }));
  }).filter((g) => g.modeles.length > 0);
}

/** Les modèles où se trouve chaque mot cherché, ceux de ce nom d'abord. */
export function chercherModeles(modeles: ModeleInfo[], saisie: string): ModeleInfo[] {
  const mots = plier(saisie).split(/\s/);
  const dans = (texte: string) => mots.every((m) => plier(texte).includes(m));
  return [
    ...modeles.filter((m) => dans(m.nom)),
    ...modeles.filter((m) => !dans(m.nom) && dans(`${m.nom} ${m.description}`)),
  ];
}

const ICONES: Record<string, NomIcone> = {
  kanban: "colonnes",
  tableau: "tableau",
  idees: "idee",
  quiz: "livre",
  predictions: "courbe",
  debat: "bifurcation",
  croquis: "crayon",
  apercu: "ecran",
  code: "code",
  flux: "flux",
  graphique: "courbe",
  diagramme: "arbre",
  "vue-2d": "plan",
  "vue-3d": "cube",
  electronique: "circuit",
  navigateur: "reseau",
  fichier: "document",
  image: "image",
  connaissances: "livre",
  methodes: "journal",
  recherche: "recherche",
};

/** L'icône d'un modèle : la sienne s'il est livré, sinon celle de sa sorte. */
export function iconeModele(m: Pick<ModeleInfo, "id" | "niveau" | "canevas">): NomIcone {
  return (m.niveau === "livre" && ICONES[m.id]) || (m.canevas ? "sousCanevas" : "carte");
}

/** Le modèle d'une carte, dans sa version d'aujourd'hui. */
export function modeleDe(lien: LienModele | undefined, modeles: ModeleInfo[]): ModeleInfo | undefined {
  return modeles.find((m) => m.id === lien?.id && m.niveau === lien.niveau);
}

/** Ce que l'en-tête d'une carte dit de son modèle ; vide si rien à signaler. */
export function marqueModele(lien: LienModele | undefined, modeles: ModeleInfo[]): string {
  if (!lien) return "";
  const actuel = modeleDe(lien, modeles);
  return [
    lien.modifiee ? tr("Modifiée") : "",
    actuel && actuel.version > lien.version ? tr("Version {version} disponible", { version: actuel.version }) : "",
  ]
    .filter(Boolean)
    .join(" · ");
}

/** La valeur d'un paramètre : la sienne, sinon son défaut. */
export function valeurDe(p: Parametre, valeurs: Valeurs): unknown {
  return valeurs[p.nom] ?? p.defaut ?? { nombre: 0, case: false, liste: [], choix: p.choix?.[0]?.valeur }[p.sorte as string] ?? "";
}

/** Un champ d'une ligne se montre-t-il, d'après les autres valeurs de la ligne ? */
export function montre(p: Parametre, champs: Parametre[], ligne: Valeurs): boolean {
  if (!p.si) return true;
  const [nom, voulue] = p.si.split("=");
  const autre = champs.find((c) => c.nom === nom);
  return !!autre && valeurDe(autre, ligne) === voulue;
}

/** Une ligne neuve d'un paramètre « liste » : le moteur lui donne son id. */
export function ligneNeuve(champs: Parametre[]): Valeurs {
  return Object.fromEntries(champs.map((c) => [c.nom, valeurDe(c, {})]));
}

/** La liste où la ligne `de` a bougé d'un cran (`pas` : -1 ou 1). */
export function deplacer<T>(liste: T[], de: number, pas: number): T[] {
  const vers = de + pas;
  if (vers < 0 || vers >= liste.length) return liste;
  const out = [...liste];
  [out[de], out[vers]] = [out[vers], out[de]];
  return out;
}
