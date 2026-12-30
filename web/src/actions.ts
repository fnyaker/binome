// La seule liste des actions de l'interface (docs/reperes.md § 1) : la palette
// (Ctrl+K) les cherche et les fait, la fenêtre « Raccourcis clavier » montre
// celles qui ont des touches. Une action neuve s'ajoute à ACTIONS ; l'écran qui
// sait la faire l'offre (`offrir`), tant qu'il est là.

import { createSignal, onCleanup } from "solid-js";

import type { Settings } from "./api";
import type { NomIcone } from "./components/Icone";
import type { ProjectSync } from "./sync";
import { tr } from "./langues/langue";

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
  { id: "palette", nom: tr("Chercher et agir"), groupe: "Partout", touches: { origine: "Ctrl+K" } },
  { id: "raccourcis", nom: tr("Raccourcis clavier"), groupe: "Partout", icone: "plan", mots: tr("touches aide"), touches: { origine: "?" } },
  { id: "arret", nom: tr("Arrêt d'urgence"), groupe: "Partout", icone: "arret", mots: tr("stop arrêter couper agents conteneurs"), touches: { reglage: "emergencyShortcut" } },
  { id: "parler", nom: tr("Maintenir pour parler"), groupe: "Partout", touches: { reglage: "voiceShortcut" } },
  { id: "capturer", nom: tr("Capturer l'écran partagé"), groupe: "Partout", touches: { reglage: "captureShortcut" } },
  { id: "annuler", nom: tr("Annuler||un geste"), groupe: "Partout", icone: "annuler", mots: tr("défaire revenir"), touches: { origine: "Ctrl+Z" } },
  { id: "retablir", nom: tr("Rétablir"), groupe: "Partout", icone: "retablir", mots: tr("refaire"), touches: { origine: "Ctrl+Maj+Z", aussi: ["Ctrl+Y"] } },
  { id: "reglages", nom: tr("Réglages"), groupe: "Partout", icone: "reglages", mots: tr("options préférences configurer") },
  { id: "reglagesProjet", nom: tr("Réglages du projet"), groupe: "Partout", icone: "reglages", mots: tr("options agents configurer") },
  { id: "nouvelles", nom: tr("Notifications"), groupe: "Partout", icone: "cloche", mots: tr("nouveautés attente échec absence résumé statistiques") },
  { id: "audit", nom: tr("Journal d'audit"), groupe: "Partout", icone: "journal", mots: tr("historique commandes agents") },
  { id: "projets", nom: tr("Revenir à la liste des projets"), groupe: "Partout", icone: "retour", mots: tr("accueil quitter fermer") },
  { id: "nouveauProjet", nom: tr("Nouveau projet"), groupe: "Partout", icone: "plus", mots: tr("créer ajouter") },
  { id: "projetModele", nom: tr("Nouveau projet d'après un modèle"), groupe: "Partout", icone: "modele", mots: tr("créer logiciel jeu hardware apprentissage") },
  { id: "importer", nom: tr("Importer un projet"), groupe: "Partout", icone: "dossier", mots: tr("fichier ouvrir binome recevoir reprendre") },
  { id: "themeEncre", nom: tr("Thème Encre"), groupe: "Partout", icone: "palette", mots: tr("sombre noir nuit apparence couleurs") },
  { id: "themePapier", nom: tr("Thème Papier"), groupe: "Partout", icone: "palette", mots: tr("clair blanc jour apparence couleurs") },
  { id: "themeSysteme", nom: tr("Thème du système"), groupe: "Partout", icone: "palette", mots: tr("automatique apparence couleurs") },
  { id: "document", nom: tr("Nouveau document"), groupe: "Partout", icone: "document", mots: tr("créer page texte écrire") },

  { id: "note", nom: tr("Nouvelle note"), groupe: "Canevas", icone: "note", mots: tr("créer idée écrire"), touches: "Double-clic" },
  { id: "carte", nom: tr("Nouvelle carte"), groupe: "Canevas", icone: "carte", mots: tr("créer html code javascript") },
  { id: "modele", nom: tr("Poser un modèle de carte"), groupe: "Canevas", icone: "modele", mots: tr("bibliothèque ajouter") },
  { id: "sousCanevas", nom: tr("Nouveau sous-canevas"), groupe: "Canevas", icone: "sousCanevas", mots: tr("créer ranger") },
  { id: "cadre", nom: tr("Nouveau cadre"), groupe: "Canevas", icone: "cadre", mots: tr("créer grouper zone section") },
  { id: "ajouter", nom: tr("Ajouter au projet"), groupe: "Canevas", icone: "plus", mots: tr("options modèle de projet") },
  { id: "code", nom: tr("Ouvrir le code du projet"), groupe: "Canevas", icone: "code", mots: tr("fichiers git modifications") },
  { id: "terminal", nom: tr("Ouvrir un terminal"), groupe: "Canevas", icone: "terminal", mots: tr("shell console bash commande ligne") },
  { id: "connaissances", nom: tr("Ouvrir la recherche et la mémoire"), groupe: "Canevas", icone: "livre", mots: tr("chercher trouver connaissances notes retenir") },
  { id: "methodes", nom: tr("Ouvrir les méthodes"), groupe: "Canevas", icone: "journal", mots: tr("manière façon de faire savoir-faire skill") },
  { id: "recherche", nom: tr("Lancer une recherche sur le web"), groupe: "Canevas", icone: "recherche", mots: tr("chercher internet approfondie sources rapport enquête") },
  { id: "equipe", nom: tr("Ouvrir l'équipe"), groupe: "Canevas", icone: "equipe", mots: tr("agents coûts budget abonnements") },
  { id: "flux", nom: tr("Ouvrir les flux de travail"), groupe: "Canevas", icone: "flux", mots: tr("automatiser étapes") },
  { id: "plusieurs", nom: tr("Choisir plusieurs éléments"), groupe: "Canevas", touches: "Maj+glisser" },
  { id: "ajouterAuChoix", nom: tr("Ajouter au choix, ou en retirer"), groupe: "Canevas", touches: "Maj+clic" },
  { id: "toutChoisir", nom: tr("Tout choisir"), groupe: "Canevas", icone: "plein", mots: tr("sélectionner"), touches: { origine: "Ctrl+A" } },
  { id: "dupliquer", nom: tr("Dupliquer le choix"), groupe: "Canevas", icone: "copier", mots: tr("copier"), touches: { origine: "Ctrl+D" } },
  { id: "copier", nom: tr("Copier, couper, coller"), groupe: "Canevas", touches: "Ctrl+C, X, V" },
  { id: "grouper", nom: tr("Grouper le choix dans un cadre"), groupe: "Canevas", icone: "cadre", mots: tr("encadrer ensemble"), touches: { origine: "Ctrl+G" } },
  { id: "ranger", nom: tr("Ranger le choix"), groupe: "Canevas", icone: "tableau", mots: tr("aligner ordonner rangées") },
  { id: "toutRanger", nom: tr("Tout ranger"), groupe: "Canevas", icone: "tableau", mots: tr("aligner ordonner rangées canevas") },
  { id: "supprimer", nom: tr("Supprimer le choix"), groupe: "Canevas", icone: "supprimer", mots: tr("effacer retirer"), touches: { origine: "Suppr", aussi: ["Retour arrière"] } },
  { id: "pousser", nom: tr("Pousser"), groupe: "Canevas", touches: "Flèches" },
  { id: "suivant", nom: tr("Élément suivant, précédent"), groupe: "Canevas", touches: "Tab, Maj+Tab" },
  { id: "entrer", nom: tr("Entrer dans l'élément, en ressortir"), groupe: "Canevas", touches: "Entrée, Échap" },
  { id: "toutVoir", nom: tr("Tout voir"), groupe: "Canevas", icone: "plein", mots: tr("vue ensemble zoom dézoomer"), touches: { origine: "Maj+1" } },
  { id: "zoomerChoix", nom: tr("Zoomer sur le choix"), groupe: "Canevas", icone: "recherche", mots: tr("agrandir"), touches: { origine: "Maj+2" } },
  { id: "zoomerCarte", nom: tr("Zoomer sur une carte"), groupe: "Canevas", touches: "Double-clic sur son en-tête" },
  { id: "taille", nom: tr("Revenir à 100 %"), groupe: "Canevas", icone: "ecran", mots: tr("zoom taille réelle"), touches: { origine: "Ctrl+0" } },
  { id: "garderVue", nom: tr("Garder cette vue"), groupe: "Canevas", icone: "signet", mots: tr("signet marque place retrouver") },
  { id: "minicarte", nom: tr("Montrer ou cacher la minicarte"), groupe: "Canevas", icone: "minicarte", mots: tr("plan vue ensemble") },
  { id: "liens", nom: tr("Montrer ou cacher tous les liens"), groupe: "Canevas", icone: "lien", mots: tr("échanges traits cartes") },
  { id: "revoir", nom: tr("Revoir ce canevas dans le temps"), groupe: "Canevas", icone: "historique", mots: tr("historique passé avant ligne du temps reprendre restaurer version") },

  { id: "ecrire", nom: tr("Écrire aux agents"), groupe: "Fil", icone: "fil", mots: tr("message conversation discuter chat") },
  { id: "demander", nom: tr("Demander à l'agent sur le choix"), groupe: "Fil", icone: "agent", mots: tr("joindre message élément") },
  { id: "envoyer", nom: tr("Envoyer"), groupe: "Fil", touches: "Entrée" },
  { id: "ligne", nom: tr("Aller à la ligne"), groupe: "Fil", touches: "Maj+Entrée" },
  { id: "reprendreMessage", nom: tr("Reprendre un message envoyé"), groupe: "Fil", touches: "Flèche haut, champ vide" },
  { id: "nommer", nom: tr("Nommer un agent"), groupe: "Fil", touches: "@" },
  { id: "commande", nom: tr("Lancer une commande"), groupe: "Fil", touches: "/" },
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
