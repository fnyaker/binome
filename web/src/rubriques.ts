// Les rubriques des deux fenêtres de réglages : leur nom, leur icône et ce
// qu'on y règle. La liste, le titre du panneau et la recherche en viennent
// tous ; e2e/rubriques.spec.ts vérifie que chaque réglage cité s'y trouve.

import type { NomIcone } from "./components/Icone";
import { REGLAGES } from "./heritage";
import { LANGUE_DE_BINOME } from "./langues/langue";
import { APPROVAL_KINDS } from "./securite";

export interface ReglageCite {
  /** Le `data-reglage` d'une ligne ou d'un groupe du panneau. */
  nom: string;
  /** Les autres mots sous lesquels on le cherche. */
  mots?: string;
}

export interface Rubrique {
  id: string;
  nom: string;
  icone: NomIcone;
  reglages: ReglageCite[];
  /** Rien ne s'y enregistre tout seul : un bouton le fait. */
  bouton?: boolean;
}

const ACCES: ReglageCite = { nom: "Accès depuis un téléphone", mots: "tailscale certificat qr associer appareil https distant propriétaire" };

const APPLICATION: Rubrique[] = [
  {
    id: "general",
    nom: "Général",
    icone: "reglages",
    reglages: [{ nom: "Ton nom", mots: "pseudo" }, { nom: LANGUE_DE_BINOME, mots: "language english français anglais traduction" }, { nom: "Thème", mots: "encre papier sombre clair apparence" }, { nom: "Accent", mots: "couleur" }],
  },
  {
    id: "agents",
    nom: "Agents et modèles",
    icone: "agent",
    reglages: [
      { nom: "Harness", mots: "modèle effort contexte max compacter détection par défaut claude codex opencode se connecter compte connexion abonnement login" },
      { nom: "Installer un harness", mots: "ajouter télécharger npm claude codex antigravity google gemini cursor copilot qwen grok kimi goose devin kilo pi serveur" },
      { nom: "Consigne des agents", mots: "prompt instructions façon de travailler règles" },
      { nom: "Dossier de travail des agents", mots: "fil copie séparée worktree isoler parallèle partage relire" },
      { nom: "Fichier réservé : se libère après (minutes sans nouvelles de l'agent, 0 : jamais)", mots: "verrou réservation cadenas" },
      { nom: "Relances d'un harness qui plante", mots: "panne erreur arrêt" },
      { nom: "Modèles de secours", mots: "repli limite panne remplacer fallback" },
      { nom: "Retour au premier modèle (minutes, 0 : à la demande)", mots: "repli secours" },
      { nom: "Échanges entre agents avant pause", mots: "relais garde-fou" },
      { nom: "Délai des observations (ms)" },
      { nom: "Montrer une version avant tous les tests", mots: "aperçu avis rapide brouillon" },
      { nom: "Tests complets d'une version montrée", mots: "aperçu arrière-plan épreuve copie" },
      { nom: "Versions montrées en attente de ton avis", mots: "aperçu file limite" },
      { nom: "Te demander avant de retirer ou changer un test", mots: "qualité garde affaiblir supprimer" },
      { nom: "Minutes données à éprouver les tests d'une bonne version", mots: "qualité défauts mutation" },
    ],
  },
  { id: "roles", nom: "Rôles", icone: "role", reglages: [{ nom: "Rôles", mots: "architecte relecteur testeur avocat consigne lecture seule modèle conseillé prompt" }] },
  {
    id: "couts",
    nom: "Coûts",
    icone: "tableau",
    reglages: [
      { nom: "Budget", mots: "plafond dépense dollars jetons durée limite prix" },
      { nom: "Prévenir à partir de ($, 0 : jamais)", mots: "alerte montant dépense" },
      { nom: "Mode économie à partir de (% de l'abonnement, 0 : jamais)", mots: "limite quota épuisé pause" },
      { nom: "Reprendre seul au renouvellement de l'abonnement", mots: "économie quota" },
    ],
  },
  {
    id: "securite",
    nom: "Sécurité et conteneurs",
    icone: "bouclier",
    reglages: [
      ...APPROVAL_KINDS.map((k) => ({ nom: `Approbation : ${k.label}`, mots: "permission autoriser demander" })),
      { nom: "Approbation : Option ajoutée au projet", mots: "permission autoriser demander refuser modèle" },
      { nom: "Approbation : Méthode du projet", mots: "permission autoriser demander refuser écrire" },
      { nom: "Approbation : Méthode de tous les projets", mots: "permission autoriser demander refuser écrire commune" },
      { nom: "Outils de Binome", mots: "permission droits retirer famille mcp" },
      { nom: "Commandes interdites", mots: "permission droits bloquer motif rm sudo" },
      { nom: "Commandes toujours demandées", mots: "permission droits accord motif rm sudo" },
      { nom: "Conteneurs", mots: "podman docker isolation" },
      { nom: "Processeurs par conteneur", mots: "cpu cœurs limite" },
      { nom: "Mémoire par conteneur (Mo)", mots: "ram limite" },
      { nom: "Cœurs offerts aux conteneurs", mots: "cpu processeurs machine attente place limite" },
      { nom: "Mémoire offerte aux conteneurs (Mo)", mots: "ram machine attente place limite" },
      { nom: "Applications à fenêtre", mots: "graphique bureau wayland x11 gtk qt sdl jeu son écran" },
      { nom: "Podman dans les conteneurs", mots: "docker imbriqué compose" },
      { nom: "Un conteneur par projet", mots: "docker podman isolé serveur machine" },
      { nom: "Barrière renforcée", mots: "gvisor sécurité isolation méfiance bac à sable noyau" },
      { nom: "Raccourci de l'arrêt d'urgence", mots: "clavier touche stop" },
    ],
  },
  {
    id: "reseau",
    nom: "Réseau",
    icone: "reseau",
    reglages: [
      { nom: "Réseau des conteneurs", mots: "liste blanche noire illimité internet" },
      { nom: "Listes cochées", mots: "npm pypi github domaines" },
      { nom: "Domaines autorisés" },
      { nom: "Domaines bloqués" },
      { nom: "Navigateur des agents", mots: "chromium site web internet" },
    ],
  },
  { id: "secrets", nom: "Secrets", icone: "cle", reglages: [{ nom: "Secrets de l'application", mots: "jeton clé api token mot de passe" }] },
  { id: "mcp", nom: "Serveurs MCP", icone: "prise", reglages: [{ nom: "Serveurs MCP", mots: "outils commande adresse" }] },
  {
    id: "services",
    nom: "Services reliés",
    icone: "reunion",
    reglages: [{ nom: "Services reliés", mots: "google gmail mail courriel agenda calendrier drive notion linear compte connexion connecteur oauth relier" }],
  },
  {
    id: "plugins",
    nom: "Plugins",
    icone: "plugin",
    reglages: [{ nom: "Plugins installés", mots: "extension module retirer version licence partout rôles" }, { nom: "Installer un plugin", mots: "extension ajouter fichier adresse zip binome-plugin proposé catalogue télécharger" }],
  },
  {
    id: "cartes",
    nom: "Cartes",
    icone: "carte",
    reglages: [
      { nom: "Réseau des cartes", mots: "internet" },
      { nom: "Historique du code des cartes", mots: "versions" },
      { nom: "Versions des fichiers : place gardée (Mo)", mots: "code historique annuler différences" },
      { nom: "Événements par seconde et par carte", mots: "bus débit" },
      { nom: "Crates permises", mots: "rust wasm bibliothèque dépendance crates.io compiler module" },
      { nom: "Compilations Rust : place gardée (Mio)", mots: "wasm cache cargo compiler module disque" },
    ],
  },
  {
    id: "code",
    nom: "Code et terminal",
    icone: "code",
    reglages: [
      { nom: "Auteur des commits", mots: "git identité nom adresse email user.name signature" },
      { nom: "Diagnostics du code", mots: "lsp erreurs avertissements serveur de langage rust-analyzer pyright pylsp typescript souligner" },
      { nom: "Terminal sur le PC, hors conteneur", mots: "shell console bash commande ligne" },
    ],
  },
  {
    id: "connaissances",
    nom: "Connaissances",
    icone: "livre",
    reglages: [
      { nom: "Recherche dans le projet", mots: "index chercher trouver éteindre" },
      { nom: "Dossiers et motifs écartés de la recherche", mots: "exclure ignorer index" },
      { nom: "Recherche par le sens", mots: "sémantique index" },
      { nom: "Modèle de sens", mots: "installer télécharger supprimer granite sémantique" },
      { nom: "Citer les sources", mots: "agents références" },
      { nom: "Mémoire écrite par les agents", mots: "retenir oublier notes" },
      { nom: "Méthodes données aux agents", mots: "manière façon savoir-faire skill" },
    ],
  },
  {
    id: "apprentissage",
    nom: "Apprentissage",
    icone: "idee",
    reglages: [
      { nom: "Explications des agents", mots: "expliquer justifier détail débutant pourquoi apprendre" },
      { nom: "Essaie d'abord", mots: "proposition prédiction chercher apprendre" },
      { nom: "Badge de confiance", mots: "incertitude sources fiable doute" },
    ],
  },
  {
    id: "dossiers",
    nom: "Dossiers et sauvegardes",
    icone: "dossier",
    reglages: [
      { nom: "Dossiers partagés", mots: "écriture lecture" },
      { nom: "Dossier des fichiers déposés", mots: "coller glisser" },
      { nom: "Sauvegarde automatique toutes les (heures)", mots: "intervalle" },
      { nom: "Garder une sauvegarde par jour, pendant (jours)" },
      { nom: "Puis une par semaine, pendant (semaines)" },
      { nom: "Sauvegarder aussi les fichiers du projet" },
      { nom: "Jamais sauvegardés", mots: "exclure" },
      { nom: "Dossier des sauvegardes" },
      { nom: "Projets sauvegardés", mots: "restaurer sauvegarder maintenant effacer" },
    ],
  },
  {
    id: "voix",
    nom: "Voix",
    icone: "voix",
    reglages: [
      { nom: "Transcription", mots: "dicter micro whisper outils de dictée du pc détection couper" },
      { nom: "Modèles de transcription", mots: "installer télécharger" },
      { nom: "Modèle utilisé", mots: "transcription" },
      { nom: "Dossier des modèles" },
      { nom: "Langue", mots: "dicter" },
      { nom: "Envoyer le message aussitôt dicté", mots: "automatique" },
      { nom: "Maintenir pour parler", mots: "raccourci touche clavier dicter" },
      { nom: "Silence qui finit une demande (secondes)", mots: "conversation converser" },
      { nom: "Temps pour annuler l'envoi (secondes)", mots: "conversation délai converser" },
      { nom: "Sensibilité du micro", mots: "conversation converser" },
      { nom: "Si l'agent travaille quand tu parles", mots: "conversation interrompre converser" },
      { nom: "Retirer les hésitations avec", mots: "conversation condenseur ollama converser" },
      { nom: "Lire les réponses à voix haute", mots: "conversation converser synthèse parler" },
      { nom: "Lire les messages", mots: "voix haute synthèse vocale parler écouter tts" },
      { nom: "Voix qui lit", mots: "lire voix haute synthèse vocale supertonic piper kokoro homme femme" },
      { nom: "Vitesse de lecture (%)", mots: "lire voix haute lent rapide" },
      { nom: "Langue lue", mots: "lire voix haute français anglais" },
      { nom: "Dire pour arrêter les agents", mots: "commande vocale" },
      { nom: "Dire pour garder la demande ouverte", mots: "commande vocale" },
      { nom: "Dire pour oublier la demande", mots: "commande vocale" },
    ],
  },
  {
    id: "images",
    nom: "Images et captures",
    icone: "image",
    reglages: [
      { nom: "Modèles d'images", mots: "créer générer retoucher openai gemini google stable diffusion localai clé api service" },
      { nom: "Taille d'une image (Mo)" },
      { nom: "Images par message" },
      { nom: "Clip : durée (secondes)", mots: "vidéo" },
      { nom: "Clip : images gardées", mots: "vidéo" },
      { nom: "Capturer l'écran partagé", mots: "raccourci touche clavier" },
    ],
  },
  {
    id: "flux",
    nom: "Flux",
    icone: "flux",
    reglages: [
      { nom: "Flux en même temps", mots: "exécutions limite automatisation" },
      { nom: "Durée d'une étape (minutes)", mots: "délai temps" },
      { nom: "Durée d'un flux (minutes)", mots: "délai temps" },
      { nom: "Flux lancés l'un par l'autre", mots: "sous-flux profondeur" },
      { nom: "Exécutions gardées par flux", mots: "historique journal" },
      { nom: "Versions gardées par flux", mots: "historique modification revenir" },
    ],
  },
  {
    id: "raccourcis",
    nom: "Raccourcis clavier",
    icone: "clavier",
    // Pas action par action : la palette montrerait deux fois « Annuler ».
    reglages: [
      { nom: "Raccourcis partout", mots: "touche combinaison palette annuler rétablir aide changer conflit" },
      { nom: "Raccourcis du canevas", mots: "touche combinaison dupliquer grouper supprimer zoom changer conflit" },
    ],
  },
  {
    id: "entretien",
    nom: "Entretien",
    icone: "entretien",
    reglages: [
      { nom: "Mises à jour", mots: "version nouvelle récente update mettre installer harness npm github image" },
      { nom: "Chercher des mises à jour", mots: "vérifier internet automatique jamais version" },
      { nom: "Place sur le disque", mots: "nettoyer libérer espace vider corbeille images conteneurs modèles compilations sauvegardes versions ménage plein" },
    ],
  },
  {
    id: "diagnostic",
    nom: "Diagnostic",
    icone: "recherche",
    reglages: [
      { nom: "Diagnostic du PC", mots: "panne problème podman docker carte graphique gpu nvidia amd modèles harness capture voix trousseau disque place aide rapport" },
      { nom: "Journal technique", mots: "log trace erreur moteur exporter bug aide" },
      { nom: "Place du journal technique (Mo, 0 : pas de journal)", mots: "log trace taille éteindre" },
    ],
  },
  {
    id: "machines",
    nom: "Machines",
    icone: "lien",
    reglages: [{ nom: "Machines reliées", mots: "PC ordinateur serveur connecter ajouter machine worker cœurs mémoire distant éteindre arrêter" }],
  },
  {
    id: "appareils",
    nom: "Appareils",
    icone: "ecran",
    reglages: [
      { nom: "Taille du texte", mots: "police grand" },
      { nom: "Vue ouverte au départ, sur téléphone", mots: "fil cartes canevas" },
      { nom: "Défilement sur le canevas", mots: "molette touchpad pavé tactile souris trackpad zoom pincer deux doigts" },
      { nom: "Me prévenir quand les agents ont fini ou m'attendent", mots: "notification alerte approbation accord avis navigateur" },
      { nom: "Même quand Binome est fermé", mots: "notification push sonner téléphone prévenir alerte écran verrouillé" },
      { nom: "Résumé à mon retour", mots: "absence nouveautés notifications bilan pause" },
      ACCES,
    ],
  },
];

/** Ce qu'un appareil invité ne peut ni voir ni changer. */
const AU_PROPRIETAIRE = ["machines", "services"];

/** Les rubriques des Réglages ; l'accès d'un téléphone, les machines et les
 * services reliés ne se montrent qu'au propriétaire, sur la machine ou sur un appareil à lui
 * (moi.ts). */
export const rubriquesApplication = (proprietaire: boolean): Rubrique[] =>
  APPLICATION.filter((r) => proprietaire || !AU_PROPRIETAIRE.includes(r.id)).map((r) => ({ ...r, reglages: r.reglages.filter((x) => proprietaire || x !== ACCES) }));

/** Un réglage hérité se cherche avec les mêmes mots qu'à l'application. */
const motsDe = (nom: string) => APPLICATION.flatMap((r) => r.reglages).find((x) => x.nom === nom)?.mots ?? "";

/** Les rubriques des Réglages du projet. */
export const RUBRIQUES_PROJET: Rubrique[] = [
  {
    id: "agents",
    nom: "Agents",
    icone: "agent",
    reglages: [{ nom: "Agents du projet", mots: "nom rôle modèle effort contexte compacter travaux en parallèle fils instances maximum permis imposer plage dossiers défaut ajouter retirer harness" }],
  },
  {
    id: "comportement",
    nom: "Comportement",
    icone: "reglages",
    reglages: [
      ...REGLAGES.map((r) => ({ nom: r.libelle, mots: `hériter remplacer ${motsDe(r.libelle)}`.trimEnd() })),
      { nom: "Accords retenus", mots: "approbation permission oublier révoquer autorisé domaine" },
    ],
  },
  {
    id: "dossiers",
    nom: "Dossiers",
    icone: "dossier",
    reglages: [{ nom: "Dossier de travail", mots: "espace-agents" }, { nom: "Dossiers partagés", mots: "écriture lecture" }],
  },
  { id: "mcp", nom: "Serveurs MCP", icone: "prise", reglages: [{ nom: "Serveurs MCP", mots: "outils commande adresse" }] },
  {
    id: "plugins",
    nom: "Plugins",
    icone: "plugin",
    reglages: [{ nom: "Plugins du projet", mots: "extension module allumer éteindre version manquant" }, { nom: "Installer un plugin", mots: "extension ajouter fichier adresse zip binome-plugin proposé catalogue télécharger" }],
  },
  { id: "secrets", nom: "Secrets", icone: "cle", reglages: [{ nom: "Secrets du projet", mots: "jeton clé api token mot de passe" }] },
  {
    id: "modele",
    nom: "Export et modèle",
    icone: "modele",
    bouton: true,
    reglages: [
      { nom: "Exporter le projet", mots: "fichier partager donner transférer autre pc sortir" },
      { nom: "Avec les fichiers du projet", mots: "exporter" },
      { nom: "Avec la conversation", mots: "exporter messages" },
      { nom: "Garder comme modèle de projet", mots: "réutiliser enregistrer gabarit copier" },
    ],
  },
  {
    id: "apparence",
    nom: "Apparence et archivage",
    icone: "palette",
    reglages: [{ nom: "Accent du projet", mots: "couleur" }, { nom: "Archiver le projet", mots: "arrêter lecture seule" }],
  },
];

export interface Trouvaille {
  rubrique: Rubrique;
  /** Le réglage à montrer ; aucun : la rubrique elle-même. */
  reglage: string | null;
}

export const plier = (texte: string): string =>
  // Stryker disable next-line MethodExpression: tout en capitales ou tout en minuscules, c'est la même comparaison
  texte
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .toLowerCase();

/** Les réglages où se trouve chaque mot cherché : les rubriques de ce nom,
 * puis les libellés, puis les mots-clés. */
export function chercher(rubriques: Rubrique[], saisie: string): Trouvaille[] {
  const mots = plier(saisie).split(/\s/).filter(Boolean);
  if (mots.length === 0) return [];
  const dans = (texte: string) => mots.every((m) => plier(texte).includes(m));
  const reglages = rubriques.flatMap((rubrique) => rubrique.reglages.map((r) => ({ rubrique, reglage: r.nom, mots: r.mots ?? "" })));
  return [
    ...rubriques.filter((r) => plier(r.nom).startsWith(mots.join(" "))).map((rubrique) => ({ rubrique, reglage: null })),
    ...reglages.filter((r) => dans(r.reglage)),
    ...reglages.filter((r) => !dans(r.reglage) && dans(`${r.reglage} ${r.mots}`)),
  ].map(({ rubrique, reglage }) => ({ rubrique, reglage }));
}

/** La rubrique où mène une touche de la liste ; `null` : pas la sienne. */
export function voisine(ids: string[], actuelle: string, touche: string): string | null {
  const i = ids.indexOf(actuelle);
  const pas: Record<string, number> = {
    ArrowDown: (i + 1) % ids.length,
    ArrowUp: (i + ids.length - 1) % ids.length,
    Home: 0,
    End: ids.length - 1,
  };
  return touche in pas ? ids[pas[touche]] : null;
}
