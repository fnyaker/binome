// Les rubriques des deux fenêtres de réglages : leur nom, leur icône et ce
// qu'on y règle. La liste, le titre du panneau et la recherche en viennent
// tous ; e2e/rubriques.spec.ts vérifie que chaque réglage cité s'y trouve.

import type { NomIcone } from "./components/Icone";
import { REGLAGES } from "./heritage";
import { LANGUE_DE_BINOME, tr } from "./langues/langue";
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

const ACCES: ReglageCite = { nom: tr("Accès depuis un téléphone"), mots: tr("tailscale certificat qr associer appareil https distant propriétaire") };

const APPLICATION: Rubrique[] = [
  {
    id: "general",
    nom: tr("Général"),
    icone: "reglages",
    reglages: [{ nom: tr("Ton nom"), mots: tr("pseudo") }, { nom: LANGUE_DE_BINOME, mots: tr("language english français anglais traduction") }, { nom: tr("Thème"), mots: tr("encre papier sombre clair apparence") }, { nom: tr("Accent"), mots: tr("couleur") }],
  },
  {
    id: "agents",
    nom: tr("Agents et modèles"),
    icone: "agent",
    reglages: [
      { nom: tr("Harness"), mots: tr("modèle effort contexte max compacter détection par défaut claude codex opencode se connecter compte connexion abonnement login") },
      { nom: tr("Installer un harness"), mots: tr("ajouter télécharger npm claude codex antigravity google gemini cursor copilot qwen grok kimi goose devin kilo pi serveur") },
      { nom: tr("Consigne des agents"), mots: tr("prompt instructions façon de travailler règles") },
      { nom: tr("Dossier de travail des agents"), mots: tr("fil copie séparée worktree isoler parallèle partage relire") },
      { nom: tr("Fichier réservé : se libère après (minutes sans nouvelles de l'agent, 0 : jamais)"), mots: tr("verrou réservation cadenas") },
      { nom: tr("Relances d'un harness qui plante"), mots: tr("panne erreur arrêt") },
      { nom: tr("Modèles de secours"), mots: tr("repli limite panne remplacer fallback") },
      { nom: tr("Retour au premier modèle (minutes, 0 : à la demande)"), mots: tr("repli secours") },
      { nom: tr("Échanges entre agents avant pause"), mots: tr("relais garde-fou") },
      { nom: tr("Délai des observations (ms)") },
      { nom: tr("Montrer une version avant tous les tests"), mots: tr("aperçu avis rapide brouillon") },
      { nom: tr("Tests complets d'une version montrée"), mots: tr("aperçu arrière-plan épreuve copie") },
      { nom: tr("Versions montrées en attente de ton avis"), mots: tr("aperçu file limite") },
      { nom: tr("Te demander avant de retirer ou changer un test"), mots: tr("qualité garde affaiblir supprimer") },
      { nom: tr("Minutes données à éprouver les tests d'une bonne version"), mots: tr("qualité défauts mutation") },
    ],
  },
  { id: "roles", nom: tr("Rôles"), icone: "role", reglages: [{ nom: tr("Rôles"), mots: tr("architecte relecteur testeur avocat consigne lecture seule modèle conseillé prompt") }] },
  {
    id: "couts",
    nom: tr("Coûts"),
    icone: "tableau",
    reglages: [
      { nom: tr("Budget"), mots: tr("plafond dépense dollars jetons durée limite prix") },
      { nom: tr("Prévenir à partir de ($, 0 : jamais)"), mots: tr("alerte montant dépense") },
      { nom: tr("Mode économie à partir de (% de l'abonnement, 0 : jamais)"), mots: tr("limite quota épuisé pause") },
      { nom: tr("Reprendre seul au renouvellement de l'abonnement"), mots: tr("économie quota") },
    ],
  },
  {
    id: "securite",
    nom: tr("Sécurité et conteneurs"),
    icone: "bouclier",
    reglages: [
      ...APPROVAL_KINDS.map((k) => ({ nom: tr("Approbation : {label}", { label: k.label }), mots: tr("permission autoriser demander") })),
      { nom: tr("Approbation : {nom}", { nom: tr("Option ajoutée au projet") }), mots: tr("permission autoriser demander refuser modèle") },
      { nom: tr("Approbation : {nom}", { nom: tr("Méthode du projet") }), mots: tr("permission autoriser demander refuser écrire") },
      { nom: tr("Approbation : {nom}", { nom: tr("Méthode de tous les projets") }), mots: tr("permission autoriser demander refuser écrire commune") },
      { nom: tr("Outils de Binome"), mots: tr("permission droits retirer famille mcp") },
      { nom: tr("Commandes interdites"), mots: tr("permission droits bloquer motif rm sudo") },
      { nom: tr("Commandes toujours demandées"), mots: tr("permission droits accord motif rm sudo") },
      { nom: tr("Conteneurs"), mots: tr("podman docker isolation") },
      { nom: tr("Processeurs par conteneur"), mots: tr("cpu cœurs limite") },
      { nom: tr("Mémoire par conteneur (Mo)"), mots: tr("ram limite") },
      { nom: tr("Cœurs offerts aux conteneurs"), mots: tr("cpu processeurs machine attente place limite") },
      { nom: tr("Mémoire offerte aux conteneurs (Mo)"), mots: tr("ram machine attente place limite") },
      { nom: tr("Applications à fenêtre"), mots: tr("graphique bureau wayland x11 gtk qt sdl jeu son écran") },
      { nom: tr("Podman dans les conteneurs"), mots: tr("docker imbriqué compose") },
      { nom: tr("Un conteneur par projet"), mots: tr("docker podman isolé serveur machine") },
      { nom: tr("Barrière renforcée"), mots: tr("gvisor sécurité isolation méfiance bac à sable noyau") },
      { nom: tr("Machines virtuelles rapides"), mots: tr("kvm qemu proxmox virtualisation vm") },
      { nom: tr("Raccourci de l'arrêt d'urgence"), mots: tr("clavier touche stop") },
    ],
  },
  {
    id: "reseau",
    nom: tr("Réseau"),
    icone: "reseau",
    reglages: [
      { nom: tr("Réseau des conteneurs"), mots: tr("liste blanche noire illimité internet") },
      { nom: tr("Listes cochées"), mots: tr("npm pypi github domaines") },
      { nom: tr("Domaines autorisés") },
      { nom: tr("Domaines bloqués") },
      { nom: tr("Navigateur des agents"), mots: tr("chromium site web internet") },
    ],
  },
  { id: "secrets", nom: tr("Secrets"), icone: "cle", reglages: [{ nom: tr("Secrets de l'application"), mots: tr("jeton clé api token mot de passe") }] },
  { id: "mcp", nom: tr("Serveurs MCP"), icone: "prise", reglages: [{ nom: tr("Serveurs MCP"), mots: tr("outils commande adresse") }] },
  {
    id: "services",
    nom: tr("Services reliés"),
    icone: "reunion",
    reglages: [{ nom: tr("Services reliés"), mots: tr("google gmail mail courriel agenda calendrier drive notion linear compte connexion connecteur oauth relier") }],
  },
  {
    id: "plugins",
    nom: tr("Plugins"),
    icone: "plugin",
    reglages: [{ nom: tr("Plugins installés"), mots: tr("extension module retirer version licence partout rôles") }, { nom: tr("Installer un plugin"), mots: tr("extension ajouter fichier adresse zip binome-plugin proposé catalogue télécharger") }],
  },
  {
    id: "cartes",
    nom: tr("Cartes"),
    icone: "carte",
    reglages: [
      { nom: tr("Réseau des cartes"), mots: tr("internet") },
      { nom: tr("Historique du code des cartes"), mots: tr("versions") },
      { nom: tr("Versions des fichiers : place gardée (Mo)"), mots: tr("code historique annuler différences") },
      { nom: tr("Événements par seconde et par carte"), mots: tr("bus débit") },
      { nom: tr("Crates permises"), mots: tr("rust wasm bibliothèque dépendance crates.io compiler module") },
      { nom: tr("Compilations Rust : place gardée (Mio)"), mots: tr("wasm cache cargo compiler module disque") },
    ],
  },
  {
    id: "code",
    nom: tr("Code et terminal"),
    icone: "code",
    reglages: [
      { nom: tr("Auteur des commits"), mots: tr("git identité nom adresse email user.name signature") },
      { nom: tr("Diagnostics du code"), mots: tr("lsp erreurs avertissements serveur de langage rust-analyzer pyright pylsp typescript souligner") },
      { nom: tr("Terminal sur le PC, hors conteneur"), mots: tr("shell console bash commande ligne") },
    ],
  },
  {
    id: "connaissances",
    nom: tr("Connaissances"),
    icone: "livre",
    reglages: [
      { nom: tr("Recherche dans le projet"), mots: tr("index chercher trouver éteindre") },
      { nom: tr("Dossiers et motifs écartés de la recherche"), mots: tr("exclure ignorer index") },
      { nom: tr("Recherche par le sens"), mots: tr("sémantique index") },
      { nom: tr("Modèle de sens"), mots: tr("installer télécharger supprimer granite sémantique") },
      { nom: tr("Citer les sources"), mots: tr("agents références") },
      { nom: tr("Mémoire écrite par les agents"), mots: tr("retenir oublier notes") },
      { nom: tr("Méthodes données aux agents"), mots: tr("manière façon savoir-faire skill") },
    ],
  },
  {
    id: "apprentissage",
    nom: tr("Apprentissage"),
    icone: "idee",
    reglages: [
      { nom: tr("Explications des agents"), mots: tr("expliquer justifier détail débutant pourquoi apprendre") },
      { nom: tr("Essaie d'abord"), mots: tr("proposition prédiction chercher apprendre") },
      { nom: tr("Badge de confiance"), mots: tr("incertitude sources fiable doute") },
    ],
  },
  {
    id: "dossiers",
    nom: tr("Dossiers et sauvegardes"),
    icone: "dossier",
    reglages: [
      { nom: tr("Dossiers partagés"), mots: tr("écriture lecture") },
      { nom: tr("Dossier des fichiers déposés"), mots: tr("coller glisser") },
      { nom: tr("Sauvegarde automatique toutes les (heures)"), mots: tr("intervalle") },
      { nom: tr("Garder une sauvegarde par jour, pendant (jours)") },
      { nom: tr("Puis une par semaine, pendant (semaines)") },
      { nom: tr("Sauvegarder aussi les fichiers du projet") },
      { nom: tr("Jamais sauvegardés"), mots: tr("exclure") },
      { nom: tr("Dossier des sauvegardes") },
      { nom: tr("Projets sauvegardés"), mots: tr("restaurer sauvegarder maintenant effacer") },
    ],
  },
  {
    id: "voix",
    nom: tr("Voix"),
    icone: "voix",
    reglages: [
      { nom: tr("Transcription"), mots: tr("dicter micro whisper outils de dictée du pc détection couper") },
      { nom: tr("Modèles de transcription"), mots: tr("installer télécharger") },
      { nom: tr("Modèle utilisé"), mots: tr("transcription") },
      { nom: tr("Dossier des modèles") },
      { nom: tr("Langue"), mots: tr("dicter") },
      { nom: tr("Envoyer le message aussitôt dicté"), mots: tr("automatique") },
      { nom: tr("Maintenir pour parler"), mots: tr("raccourci touche clavier dicter") },
      { nom: tr("Silence qui finit une demande (secondes)"), mots: tr("conversation converser") },
      { nom: tr("Temps pour annuler l'envoi (secondes)"), mots: tr("conversation délai converser") },
      { nom: tr("Sensibilité du micro"), mots: tr("conversation converser") },
      { nom: tr("Si l'agent travaille quand tu parles"), mots: tr("conversation interrompre converser") },
      { nom: tr("Retirer les hésitations avec"), mots: tr("conversation condenseur ollama converser") },
      { nom: tr("Lire les réponses à voix haute"), mots: tr("conversation converser synthèse parler") },
      { nom: tr("Lire les messages"), mots: tr("voix haute synthèse vocale parler écouter tts") },
      { nom: tr("Voix qui lit"), mots: tr("lire voix haute synthèse vocale supertonic piper kokoro homme femme") },
      { nom: tr("Vitesse de lecture (%)"), mots: tr("lire voix haute lent rapide") },
      { nom: tr("Langue lue"), mots: tr("lire voix haute français anglais") },
      { nom: tr("Dire pour arrêter les agents"), mots: tr("commande vocale") },
      { nom: tr("Dire pour garder la demande ouverte"), mots: tr("commande vocale") },
      { nom: tr("Dire pour oublier la demande"), mots: tr("commande vocale") },
    ],
  },
  {
    id: "images",
    nom: tr("Images et captures"),
    icone: "image",
    reglages: [
      { nom: tr("Modèles d'images"), mots: tr("créer générer retoucher openai gemini google stable diffusion localai clé api service") },
      { nom: tr("Taille d'une image (Mo)") },
      { nom: tr("Images par message") },
      { nom: tr("Clip : durée (secondes)"), mots: tr("vidéo") },
      { nom: tr("Clip : images gardées"), mots: tr("vidéo") },
      { nom: tr("Capturer l'écran partagé"), mots: tr("raccourci touche clavier") },
    ],
  },
  {
    id: "flux",
    nom: tr("Flux"),
    icone: "flux",
    reglages: [
      { nom: tr("Flux en même temps"), mots: tr("exécutions limite automatisation") },
      { nom: tr("Durée d'une étape (minutes)"), mots: tr("délai temps") },
      { nom: tr("Durée d'un flux (minutes)"), mots: tr("délai temps") },
      { nom: tr("Flux lancés l'un par l'autre"), mots: tr("sous-flux profondeur") },
      { nom: tr("Exécutions gardées par flux"), mots: tr("historique journal") },
      { nom: tr("Versions gardées par flux"), mots: tr("historique modification revenir") },
    ],
  },
  {
    id: "raccourcis",
    nom: tr("Raccourcis clavier"),
    icone: "clavier",
    // Pas action par action : la palette montrerait deux fois « Annuler ».
    reglages: [
      { nom: tr("Raccourcis partout"), mots: tr("touche combinaison palette annuler rétablir aide changer conflit") },
      { nom: tr("Raccourcis du canevas"), mots: tr("touche combinaison dupliquer grouper supprimer zoom changer conflit") },
    ],
  },
  {
    id: "entretien",
    nom: tr("Entretien"),
    icone: "entretien",
    reglages: [
      { nom: tr("Mises à jour"), mots: tr("version nouvelle récente update mettre installer harness npm github image") },
      { nom: tr("Chercher des mises à jour"), mots: tr("vérifier internet automatique jamais version") },
      { nom: tr("Place sur le disque"), mots: tr("nettoyer libérer espace vider corbeille images conteneurs modèles compilations sauvegardes versions ménage plein") },
    ],
  },
  {
    id: "diagnostic",
    nom: tr("Diagnostic"),
    icone: "recherche",
    reglages: [
      { nom: tr("Diagnostic du PC"), mots: tr("panne problème podman docker carte graphique gpu nvidia amd modèles harness capture voix trousseau disque place aide rapport") },
      { nom: tr("Journal technique"), mots: tr("log trace erreur moteur exporter bug aide") },
      { nom: tr("Place du journal technique (Mo, 0 : pas de journal)"), mots: tr("log trace taille éteindre") },
    ],
  },
  {
    id: "machines",
    nom: tr("Machines"),
    icone: "lien",
    reglages: [{ nom: tr("Machines reliées"), mots: tr("PC ordinateur serveur connecter ajouter machine worker cœurs mémoire distant éteindre arrêter") }],
  },
  {
    id: "appareils",
    nom: tr("Appareils"),
    icone: "ecran",
    reglages: [
      { nom: tr("Taille du texte"), mots: tr("police grand") },
      { nom: tr("Vue ouverte au départ, sur téléphone"), mots: tr("fil cartes canevas") },
      { nom: tr("Défilement sur le canevas"), mots: tr("molette touchpad pavé tactile souris trackpad zoom pincer deux doigts") },
      { nom: tr("Me prévenir quand les agents ont fini ou m'attendent"), mots: tr("notification alerte approbation accord avis navigateur") },
      { nom: tr("Même quand Binome est fermé"), mots: tr("notification push sonner téléphone prévenir alerte écran verrouillé") },
      { nom: tr("Résumé à mon retour"), mots: tr("absence nouveautés notifications bilan pause") },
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
    nom: tr("Agents"),
    icone: "agent",
    reglages: [{ nom: tr("Agents du projet"), mots: tr("nom rôle modèle effort contexte compacter travaux en parallèle fils instances maximum permis imposer plage dossiers défaut ajouter retirer harness") }],
  },
  {
    id: "comportement",
    nom: tr("Comportement"),
    icone: "reglages",
    reglages: [
      ...REGLAGES.map((r) => ({ nom: r.libelle, mots: tr("hériter remplacer {motsDe}", { motsDe: motsDe(r.libelle) }).trimEnd() })),
      { nom: tr("Accords retenus"), mots: tr("approbation permission oublier révoquer autorisé domaine") },
    ],
  },
  {
    id: "dossiers",
    nom: tr("Dossiers"),
    icone: "dossier",
    reglages: [{ nom: tr("Dossier de travail"), mots: tr("espace-agents") }, { nom: tr("Dossiers partagés"), mots: tr("écriture lecture") }],
  },
  { id: "mcp", nom: tr("Serveurs MCP"), icone: "prise", reglages: [{ nom: tr("Serveurs MCP"), mots: tr("outils commande adresse") }] },
  {
    id: "plugins",
    nom: tr("Plugins"),
    icone: "plugin",
    reglages: [{ nom: tr("Plugins du projet"), mots: tr("extension module allumer éteindre version manquant") }, { nom: tr("Installer un plugin"), mots: tr("extension ajouter fichier adresse zip binome-plugin proposé catalogue télécharger") }],
  },
  { id: "secrets", nom: tr("Secrets"), icone: "cle", reglages: [{ nom: tr("Secrets du projet"), mots: tr("jeton clé api token mot de passe") }] },
  {
    id: "modele",
    nom: tr("Export et modèle"),
    icone: "modele",
    bouton: true,
    reglages: [
      { nom: tr("Exporter le projet"), mots: tr("fichier partager donner transférer autre pc sortir") },
      { nom: tr("Avec les fichiers du projet"), mots: tr("exporter") },
      { nom: tr("Avec la conversation"), mots: tr("exporter messages") },
      { nom: tr("Garder comme modèle de projet"), mots: tr("réutiliser enregistrer gabarit copier") },
    ],
  },
  {
    id: "apparence",
    nom: tr("Apparence et archivage"),
    icone: "palette",
    reglages: [{ nom: tr("Accent du projet"), mots: tr("couleur") }, { nom: tr("Archiver le projet"), mots: tr("arrêter lecture seule") }],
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
