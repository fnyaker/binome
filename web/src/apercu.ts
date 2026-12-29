// Les recettes du projet et la carte Aperçu vues de l'interface
// (docs/apercu.md) : ce qui se calcule sans la page.

import { tr } from "./langues/langue";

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
  /** Elle se regarde dans la carte : ni sur le bureau, ni sans page. */
  page: boolean;
  /** Elle ouvre une fenêtre, et non une page web. */
  ecran: boolean;
  /** Sa fenêtre est sur le bureau de l'humain. */
  bureau: boolean;
  /** Elle lance les services d'un fichier Compose. */
  services: boolean;
  /** Un agent demande l'avis de l'humain : sa question, parfois vide. */
  avis: string | null;
  /** L'agent qui reçoit l'avis ; `null` : le projet n'en a pas. */
  interlocuteur: { id: string; nom: string; harness: string } | null;
}

export interface Recette {
  /** Absente quand `compose` la remplace. */
  commande?: string;
  description?: string;
  serveur?: boolean;
  dossier?: string;
  port?: number;
  ecran?: boolean;
  compose?: string;
}

/** La commande que l'humain donne pour montrer son application. */
export type Commande = Pick<Recette, "commande" | "dossier" | "port" | "ecran">;

/** Un service du projet et l'état que donne le moteur de conteneurs. */
export interface Service {
  nom: string;
  image: string | null;
  /** Son image se fabrique ici. */
  fabrique: boolean;
  /** Le mot du moteur : `running`, `exited`, `created`… ou `absent`. */
  etat: string;
  detail: string;
  ports: { conteneur: number; pc: number | null }[];
}

/** La réponse de `GET …/recettes/{nom}/services`. */
export interface EtatServices {
  /** Ce qui se lancera ; `null` : le fichier est refusé. */
  detail: string | null;
  refus: string | null;
  /** Ses données d'essai peuvent se remettre à zéro. */
  donnees: boolean;
  services: Service[];
}

/** Ce que lance une recette, en une ligne. */
export const quoi = (r: Recette): string => (r.compose ? tr("Services de {compose}", { compose: r.compose }) : (r.commande ?? ""));

/** Où se joint un port d'un service. */
export const direPort = (p: Service["ports"][number]): string =>
  p.pc === null ? tr("port {conteneur}, entre services", { conteneur: p.conteneur }) : `127.0.0.1:${p.pc}`;

/** L'état d'un service en un mot, et son ton. */
export function direService(s: Service): { mot: string; ton: "" | "marche" | "danger" } {
  if (s.etat === "running") {
    return s.detail.includes("(unhealthy)") ? { mot: tr("En mauvaise santé"), ton: "danger" } : { mot: tr("En marche"), ton: "marche" };
  }
  // pas-un-texte : ce qu'écrit Docker
  if (s.etat === "exited") return s.detail.startsWith("Exited (0)") ? { mot: tr("Fini"), ton: "" } : { mot: tr("Arrêté"), ton: "danger" };
  return { mot: s.etat === "absent" ? tr("Pas encore là") : tr("Démarre"), ton: "" };
}

/** Ce que l'humain pense d'un aperçu (`ChoixAvis` du protocole). */
export type ChoixAvis = "bon" | "changer" | "annuler";

/** La réponse de `GET …/recettes`. */
export interface TableauRecettes {
  recettes: Record<string, Recette>;
  erreur: string | null;
  /** D'après les fichiers du projet, tant qu'il n'a pas de recettes. */
  proposees: Record<string, Recette> | null;
  /** Les applications vues dans les sous-dossiers, tant que rien ne se montre. */
  applications: { dossier: string; commande: string }[];
  executions: Execution[];
  adresses: Record<string, string>;
}

/** Les tailles d'écran, les mêmes que l'outil `capturer_apercu`. */
export const TAILLES = [
  { id: "pc", libelle: tr("Ordinateur"), largeur: 1280, hauteur: 800 },
  { id: "tablette", libelle: tr("Tablette"), largeur: 820, hauteur: 1180 },
  { id: "telephone", libelle: tr("Téléphone"), largeur: 390, hauteur: 844 },
] as const;

export type Taille = (typeof TAILLES)[number]["id"];

/** La recette que montre une carte Aperçu ; `null` pour une autre carte. */
export function apercuDe(el: { manifeste?: unknown }): string | null {
  const m = el.manifeste as { apercu?: unknown } | null | undefined;
  return typeof m?.apercu === "string" && m.apercu ? m.apercu : null;
}

/** La recette qui remet les données d'essai à zéro : elle demande un oui. */
export const DONNEES = "donnees";

/** La première carte qui montre cette recette. */
export const carteApercu = (elements: Record<string, { manifeste?: unknown }>, recette: string): string | null =>
  Object.keys(elements).find((id) => apercuDe(elements[id]) === recette) ?? null;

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
  preparation: tr("Se prépare"),
  "en-cours": tr("En cours"),
  prete: tr("En marche"),
  reussie: tr("Réussie"),
  echouee: tr("Échouée"),
  arretee: tr("Arrêtée"),
  "trop-longue": tr("Trop longue"),
};

/** L'état d'une exécution, en mots. */
export function dire(e: Execution | undefined): string {
  if (!e) return tr("Pas lancée");
  if (e.bureau && e.etat === "prete") return tr("Sur ton bureau");
  return e.serveur && e.etat === "en-cours" ? tr("Démarre") : MOTS[e.etat];
}

export function enCours(e: Execution | undefined): boolean {
  return !!e && ["preparation", "en-cours", "prete"].includes(e.etat);
}

/** En marche, sans page à montrer ici : des services, ou une fenêtre sur le
 * bureau. Une application qui s'arrête n'est déjà plus montrée. */
export const sansPage = (e: Execution | undefined): boolean => e?.etat === "prete" && !!e.montree && !e.page;

export const enEchec = (e: Execution | undefined): boolean => e?.etat === "echouee" || e?.etat === "trop-longue";

/** Pourquoi l'application ne se montre pas, ou plus. */
export function direEchec(e: Execution): string {
  if (e.montree) return tr("La nouvelle version ne démarre pas : voici la dernière qui marche.");
  if (e.etat === "trop-longue") {
    if (e.ecran) return tr("L'application n'a ouvert aucune fenêtre.");
    return e.services ? tr("Les services ne sont pas prêts à temps.") : tr("L'application n'a pas répondu à temps.");
  }
  if (e.services) return tr("Les services ne tournent pas.");
  return e.code === null ? tr("L'application s'est arrêtée.") : tr("L'application s'est arrêtée (code {code}).", { code: e.code });
}

/** Pourquoi elle tarde peut-être, pendant qu'elle démarre. */
export function direAttente(e: Execution, port: number | undefined): string {
  if (e.services) return tr("Pas encore de réponse. Télécharger ou fabriquer les images peut prendre plusieurs minutes.");
  if (e.ecran)
    return tr("Pas encore de fenêtre. Une première compilation peut être longue ; sinon, vérifie que l'application en ouvre une.");
  return tr("Pas encore de réponse. Une première installation peut être longue ; sinon, l'application doit écouter le port {port}.", { port: port ?? "$PORT" });
}

/** Le paquet qui manque, d'après ce que l'application a écrit. */
export function manque(resume: string | null): string | null {
  const paquets = /Paquets Debian : (.+)\./.exec(resume ?? "");
  if (paquets) return tr("Il manque des paquets sur ce PC. Sous Debian ou Ubuntu : sudo apt install {paquets}", { paquets: paquets[1] });
  const solution = tr("ajoute son paquet Debian à « paquets » dans .binome/recettes.json.");
  const lib = /([\w.+-]+\.so[\w.]*): cannot open shared object file/.exec(resume ?? "");
  if (lib) return tr("Il manque la bibliothèque {bibliotheque} : {solution}", { bibliotheque: lib[1], solution });
  const module = /No module named '([\w.]+)'/.exec(resume ?? "");
  return module && tr("Il manque le module Python « {module} » : {solution}", { module: module[1], solution });
}

/** Un avis que l'humain n'a pas encore donné, et la carte où le donner. */
export interface AvisAttendu {
  recette: string;
  /** Parfois vide. */
  question: string;
  /** Le nom de l'agent qui attend. */
  nom: string;
  carte: string;
  canevas: string;
}

/** Les avis attendus. Sans application en marche ou sans carte Aperçu, il n'y a
 * nulle part où répondre : la demande reste dans le fil. */
export function avisAttendus(
  executions: Execution[],
  elements: Record<string, { canvas: string; manifeste?: unknown }>,
): AvisAttendu[] {
  return executions.flatMap((e) => {
    if (e.avis === null || !e.montree || !e.interlocuteur) return [];
    const carte = carteApercu(elements, e.recette);
    if (!carte) return [];
    const canevas = elements[carte].canvas;
    return [{ recette: e.recette, question: e.avis, nom: e.interlocuteur.nom, carte, canevas }];
  });
}

/** Le port que l'application annonce dans son journal (« http://localhost:3000 »,
 * « listening on port 3000 ») : le dernier cité. */
export function portAnnonce(journal: string): number | null {
  const vus = [...journal.matchAll(/(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]):(\d{2,5})\b|\bport[ :=]+(\d{2,5})\b/gi)];
  const port = Number(vus.at(-1)?.slice(1).find(Boolean));
  return port > 0 && port < 65536 ? port : null;
}

/** Les dernières lignes d'un journal. */
export const finJournal = (journal: string, lignes: number): string =>
  journal.trimEnd().split("\n").slice(-lignes).join("\n");

/** Ce que l'humain demande à l'agent d'un clic, plutôt que de l'écrire. */
export const demandes = {
  preparer: (recette: string) =>
    tr("Prépare l'aperçu de ce projet. Écris la recette « {recette} » (voir lister_recettes) : elle sert l'application sur $PORT. Lance-la, vérifie-la avec capturer_apercu, puis demande-moi mon avis avec demander_avis.", { recette }),
  corriger: (recette: string, probleme: string) =>
    tr("L'aperçu ne marche pas. Corrige-le, relance la recette « {recette} », puis vérifie avec capturer_apercu.\n\n```\n{journal}\n```", { recette, journal: probleme.trim() || tr("Rien d'écrit dans le journal.") }),
  services: (fichier: string, probleme: string) =>
    tr("Les services de {fichier} ne partent pas. Corrige-les sans rien ouvrir de plus sur le PC, puis relance-les avec deployer.\n\n```\n{probleme}\n```", { fichier, probleme }),
};

/** L'adresse à montrer, si une version répond. */
export function adresseDe(adresses: Record<string, string>, e: Execution | undefined): string | null {
  return (e?.montree && e.page && adresses[e.recette]) || null;
}

/** Lit les recettes sans revenir en arrière : si le WebSocket annonce un état
 * pendant que la réponse arrive, c'est lui le plus récent. */
export function relecture(lister: () => Promise<TableauRecettes>) {
  let annonces = 0;
  // Stryker disable next-line ArrayDeclaration: lue seulement après une annonce, qui la remplace
  let dernieres: Execution[] = [];
  return {
    recevoir(executions: Execution[]) {
      // Stryker disable next-line AssignmentOperator: seul compte que le nombre change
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
