// La seule liste des actions de l'interface (docs/reperes.md § 1) : la palette
// (Ctrl+K) les cherche et les fait, la fenêtre « Raccourcis clavier » montre
// celles qui ont des touches. Une action neuve s'ajoute à ACTIONS ; l'écran qui
// sait la faire l'offre (`offrir`), tant qu'il est là.

import { createSignal, onCleanup } from "solid-js";

import type { Settings } from "./api";
import type { NomIcone } from "./components/Icone";
import { tr } from "./langues/langue";
import type { ProjectSync } from "./sync";

export type Groupe = "Partout" | "Canevas" | "Fil";
/** Les raccourcis que l'humain règle lui-même. */
export type ToucheReglee = "emergencyShortcut" | "voiceShortcut" | "captureShortcut";
export type Regles = Pick<Settings, ToucheReglee | "shortcuts">;

export interface Action {
  id: string;
  nom: string;
  groupe: Groupe;
  /** Absente : un geste de la main ou du clavier, que la palette ne fait pas. */
  icone?: NomIcone;
  /** Les autres mots sous lesquels on la cherche. */
  mots?: string;
  /** Un geste fixe ; un raccourci d'origine, que l'humain peut changer (`aussi` :
   * ses autres touches d'origine) ; ou le réglage à part qui le donne. */
  touches?: string | { origine: string; aussi?: string[] } | { reglage: ToucheReglee };
}

// Stryker disable StringLiteral,ObjectLiteral: des libellés, des mots et des icônes ; ceux qui comptent sont vérifiés
export const ACTIONS = [
  { id: "palette", nom: "Chercher et agir", groupe: "Partout", touches: { origine: "Ctrl+K" } },
  { id: "raccourcis", nom: "Raccourcis clavier", groupe: "Partout", icone: "plan", mots: "touches aide", touches: { origine: "?" } },
  { id: "arret", nom: "Arrêt d'urgence", groupe: "Partout", icone: "arret", mots: "stop arrêter couper agents conteneurs", touches: { reglage: "emergencyShortcut" } },
  { id: "parler", nom: "Maintenir pour parler", groupe: "Partout", touches: { reglage: "voiceShortcut" } },
  { id: "capturer", nom: "Capturer l'écran partagé", groupe: "Partout", touches: { reglage: "captureShortcut" } },
  { id: "annuler", nom: "Annuler", groupe: "Partout", icone: "annuler", mots: "défaire revenir", touches: { origine: "Ctrl+Z" } },
  { id: "retablir", nom: "Rétablir", groupe: "Partout", icone: "retablir", mots: "refaire", touches: { origine: "Ctrl+Maj+Z", aussi: ["Ctrl+Y"] } },
  { id: "reglages", nom: "Réglages", groupe: "Partout", icone: "reglages", mots: "options préférences configurer" },
  { id: "reglagesProjet", nom: "Réglages du projet", groupe: "Partout", icone: "reglages", mots: "options agents configurer" },
  { id: "nouvelles", nom: "Notifications", groupe: "Partout", icone: "cloche", mots: "nouveautés attente échec absence résumé statistiques" },
  { id: "audit", nom: "Journal d'audit", groupe: "Partout", icone: "journal", mots: "historique commandes agents" },
  { id: "projets", nom: "Revenir à la liste des projets", groupe: "Partout", icone: "retour", mots: "accueil quitter fermer" },
  { id: "nouveauProjet", nom: "Nouveau projet", groupe: "Partout", icone: "plus", mots: "créer ajouter" },
  { id: "projetModele", nom: "Nouveau projet d'après un modèle", groupe: "Partout", icone: "modele", mots: "créer logiciel jeu hardware apprentissage" },
  { id: "importer", nom: "Importer un projet", groupe: "Partout", icone: "dossier", mots: "fichier ouvrir binome recevoir reprendre" },
  { id: "themeEncre", nom: "Thème Encre", groupe: "Partout", icone: "palette", mots: "sombre noir nuit apparence couleurs" },
  { id: "themePapier", nom: "Thème Papier", groupe: "Partout", icone: "palette", mots: "clair blanc jour apparence couleurs" },
  { id: "themeSysteme", nom: "Thème du système", groupe: "Partout", icone: "palette", mots: "automatique apparence couleurs" },
  { id: "document", nom: "Nouveau document", groupe: "Partout", icone: "document", mots: "créer page texte écrire" },

  { id: "note", nom: "Nouvelle note", groupe: "Canevas", icone: "note", mots: "créer idée écrire", touches: "Double-clic" },
  { id: "carte", nom: "Nouvelle carte", groupe: "Canevas", icone: "carte", mots: "créer html code javascript" },
  { id: "modele", nom: "Poser un modèle de carte", groupe: "Canevas", icone: "modele", mots: "bibliothèque ajouter" },
  { id: "sousCanevas", nom: "Nouveau sous-canevas", groupe: "Canevas", icone: "sousCanevas", mots: "créer ranger" },
  { id: "cadre", nom: "Nouveau cadre", groupe: "Canevas", icone: "cadre", mots: "créer grouper zone section" },
  { id: "ajouter", nom: "Ajouter au projet", groupe: "Canevas", icone: "plus", mots: "options modèle de projet" },
  { id: "code", nom: "Ouvrir le code du projet", groupe: "Canevas", icone: "code", mots: "fichiers git modifications" },
  { id: "terminal", nom: "Ouvrir un terminal", groupe: "Canevas", icone: "terminal", mots: "shell console bash commande ligne" },
  { id: "connaissances", nom: "Ouvrir la recherche et la mémoire", groupe: "Canevas", icone: "livre", mots: "chercher trouver connaissances notes retenir" },
  { id: "methodes", nom: "Ouvrir les méthodes", groupe: "Canevas", icone: "journal", mots: "manière façon de faire savoir-faire skill" },
  { id: "recherche", nom: "Lancer une recherche sur le web", groupe: "Canevas", icone: "recherche", mots: "chercher internet approfondie sources rapport enquête" },
  { id: "equipe", nom: "Ouvrir l'équipe", groupe: "Canevas", icone: "equipe", mots: "agents coûts budget abonnements" },
  { id: "flux", nom: "Ouvrir les flux de travail", groupe: "Canevas", icone: "flux", mots: "automatiser étapes" },
  { id: "plusieurs", nom: "Choisir plusieurs éléments", groupe: "Canevas", touches: "Maj+glisser" },
  { id: "ajouterAuChoix", nom: "Ajouter au choix, ou en retirer", groupe: "Canevas", touches: "Maj+clic" },
  { id: "toutChoisir", nom: "Tout choisir", groupe: "Canevas", icone: "plein", mots: "sélectionner", touches: { origine: "Ctrl+A" } },
  { id: "dupliquer", nom: "Dupliquer le choix", groupe: "Canevas", icone: "copier", mots: "copier", touches: { origine: "Ctrl+D" } },
  { id: "copier", nom: "Copier, couper, coller", groupe: "Canevas", touches: "Ctrl+C, X, V" },
  { id: "grouper", nom: "Grouper le choix dans un cadre", groupe: "Canevas", icone: "cadre", mots: "encadrer ensemble", touches: { origine: "Ctrl+G" } },
  { id: "ranger", nom: "Ranger le choix", groupe: "Canevas", icone: "tableau", mots: "aligner ordonner rangées" },
  { id: "toutRanger", nom: "Tout ranger", groupe: "Canevas", icone: "tableau", mots: "aligner ordonner rangées canevas" },
  { id: "supprimer", nom: "Supprimer le choix", groupe: "Canevas", icone: "supprimer", mots: "effacer retirer", touches: { origine: "Suppr", aussi: ["Retour arrière"] } },
  { id: "pousser", nom: "Pousser", groupe: "Canevas", touches: "Flèches" },
  { id: "suivant", nom: "Élément suivant, précédent", groupe: "Canevas", touches: "Tab, Maj+Tab" },
  { id: "entrer", nom: "Entrer dans l'élément, en ressortir", groupe: "Canevas", touches: "Entrée, Échap" },
  { id: "toutVoir", nom: "Tout voir", groupe: "Canevas", icone: "plein", mots: "vue ensemble zoom dézoomer", touches: { origine: "Maj+1" } },
  { id: "zoomerChoix", nom: "Zoomer sur le choix", groupe: "Canevas", icone: "recherche", mots: "agrandir", touches: { origine: "Maj+2" } },
  { id: "zoomerCarte", nom: "Zoomer sur une carte", groupe: "Canevas", touches: "Double-clic sur son en-tête" },
  { id: "taille", nom: "Revenir à 100 %", groupe: "Canevas", icone: "ecran", mots: "zoom taille réelle", touches: { origine: "Ctrl+0" } },
  { id: "garderVue", nom: "Garder cette vue", groupe: "Canevas", icone: "signet", mots: "signet marque place retrouver" },
  { id: "minicarte", nom: "Montrer ou cacher la minicarte", groupe: "Canevas", icone: "minicarte", mots: "plan vue ensemble" },
  { id: "liens", nom: "Montrer ou cacher tous les liens", groupe: "Canevas", icone: "lien", mots: "échanges traits cartes" },
  { id: "revoir", nom: "Revoir ce canevas dans le temps", groupe: "Canevas", icone: "historique", mots: "historique passé avant ligne du temps reprendre restaurer version" },

  { id: "ecrire", nom: "Écrire aux agents", groupe: "Fil", icone: "fil", mots: "message conversation discuter chat" },
  { id: "demander", nom: "Demander à l'agent sur le choix", groupe: "Fil", icone: "agent", mots: "joindre message élément" },
  { id: "envoyer", nom: "Envoyer", groupe: "Fil", touches: "Entrée" },
  { id: "ligne", nom: "Aller à la ligne", groupe: "Fil", touches: "Maj+Entrée" },
  { id: "reprendreMessage", nom: "Reprendre un message envoyé", groupe: "Fil", touches: "Flèche haut, champ vide" },
  { id: "nommer", nom: "Nommer un agent", groupe: "Fil", touches: "@" },
  { id: "commande", nom: "Lancer une commande", groupe: "Fil", touches: "/" },
] as const satisfies Action[];
// Stryker restore StringLiteral,ObjectLiteral

export type IdAction = (typeof ACTIONS)[number]["id"];

/** Les touches d'une action ; `null` : elle n'en a pas, ou on ne les connaît pas encore. */
export function touchesDe(a: Action, regles: Regles | null): string | null {
  if (typeof a.touches !== "object") return a.touches ?? null;
  if ("origine" in a.touches) return regles?.shortcuts[a.id] ?? a.touches.origine;
  return regles?.[a.touches.reglage] || null;
}

// ---- Ce que l'écran sait faire en ce moment ----------------------------------

/** Ce qu'on peut trouver et ouvrir dans la palette. */
export interface Entree {
  /** La même d'une fois à l'autre : ce qui sert souvent remonte. */
  cle: string;
  nom: string;
  icone: NomIcone;
  /** Où cela se trouve : son canevas, sa rubrique. */
  detail?: string;
  mots?: string;
  touches?: string | null;
  /** L'endroit où l'humain se trouve déjà. */
  ici?: boolean;
  agir: () => void;
}

/** Faire l'action, ou dire d'abord si elle a un sens ici. */
export type Geste = (() => void) | { si: () => boolean; agir: () => void };

export interface Offre {
  gestes?: Partial<Record<IdAction, Geste>>;
  /** Des actions qui dépendent du projet : poser tel modèle, ouvrir telle rubrique. */
  autres?: () => Entree[];
  /** Où l'on peut aller. */
  lieux?: () => Entree[];
  /** Le projet dont le contenu se cherche. */
  projet?: ProjectSync;
}

const [offres, setOffres] = createSignal<Offre[]>([]);

/** Un écran offre ce qu'il sait faire, jusqu'à ce qu'il se ferme. */
export function offrir(o: Offre) {
  setOffres((l) => [...l, o]);
  onCleanup(() => setOffres((l) => l.filter((x) => x !== o)));
}

/** Les actions qui ont un sens ici, dans l'ordre de la liste. */
export function actionsOffertes(regles: Regles | null): Entree[] {
  const entrees: Entree[] = [];
  for (const a of ACTIONS as readonly Action[]) {
    // Le dernier écran ouvert l'emporte.
    const geste = offres().findLast((o) => o.gestes?.[a.id as IdAction])?.gestes?.[a.id as IdAction];
    if (!geste || !a.icone) continue;
    if (typeof geste !== "function" && !geste.si()) continue;
    entrees.push({
      cle: `action:${a.id}`,
      nom: a.nom,
      icone: a.icone,
      mots: a.mots,
      touches: touchesDe(a, regles),
      agir: typeof geste === "function" ? geste : geste.agir,
    });
  }
  return [...entrees, ...offres().flatMap((o) => o.autres?.() ?? [])];
}

/** Tous les endroits où aller, dans l'ordre des écrans qui les offrent. */
export const lieuxOfferts = (): Entree[] => offres().flatMap((o) => o.lieux?.() ?? []);

/** Le projet ouvert, dont le contenu se cherche ; `undefined` : aucun. */
export const projetOffert = (): ProjectSync | undefined => offres().find((o) => o.projet)?.projet;
