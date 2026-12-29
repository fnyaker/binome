// Les plugins vus de l'interface (docs/plugins.md) : les routes du moteur et
// ce qu'on en dit. Le moteur vérifie les paquets ; ici, rien n'est décidé.

import { type ServeurMcp, sessionToken } from "./api";
import { demander, direTaille } from "./echange";
import { propre } from "./fichier";
import { tr, trn } from "./langues/langue";

export interface Fiche {
  nom: string;
  version: string;
  empreinte: string;
  description: string;
  auteur: string;
  licence: string;
  site: string;
  /** D'où il a été pris. */
  adresse?: string;
  poids: number;
  fichiers: number;
  /** Sa licence permet de le donner. */
  redistribuable: boolean;
  icone: boolean;
  modeles: { id: string; nom: string; description: string; genre: "carte" | "canevas" | "flux" }[];
  roles: string[];
  methodes: string[];
  serveurs: string[];
  /** Ce que ses cartes demanderont, en clair ; vide : rien. */
  droits: string[];
  /** Ce que Binome a ignoré, et pourquoi. */
  remarques: string[];
}

/** Un plugin installé, dans une version. */
export interface Vu extends Fiche {
  le: string;
  partout: boolean;
  projets: { id: string; nom: string }[];
  /** Il vient du catalogue de Binome, qui le met à jour. */
  suivi: boolean;
}

/** Un paquet lu et mis de côté : rien n'est encore installé. */
export interface Examen {
  plugin: Fiche;
  deja: null | "identique" | "autre-version" | "autre-contenu" | "remplace";
}

/** Ce qu'un projet dit d'un plugin. */
export interface DuProjet {
  nom: string;
  version: string;
  empreinte: string;
  adresse?: string;
  allume: boolean;
  /** Il suit « Dans tous les projets ». */
  herite: boolean;
  utilise: boolean;
  etat: "pret" | "en-attente" | "absent";
  fiche?: Fiche;
}

/** Le plugin d'une carte, dans la réponse de son adresse. */
export interface PluginDeCarte {
  nom: string;
  etat: "pret" | "eteint" | "en-attente" | "absent";
}

/** Un plugin que Binome connaît sans le contenir (docs/plugins.md § 7). */
export interface Propose {
  nom: string;
  titre: string;
  version: string;
  empreinte: string;
  description: string;
  licence: string;
  /** Ce qui sera téléchargé, en octets. */
  poids: number;
  installe: boolean;
  /** Les droits que sa nouvelle version demande en plus, et qui attendent un accord. */
  enPlus: string[];
}

/** Une carte de plugin qui ouvre un fichier (docs/plugins.md § 6). */
export interface Avec {
  plugin: string;
  titre: string;
  modele: string;
  parametre: string;
  etat: "pret" | "eteint" | "a-telecharger";
  poids?: number;
}

const JSON_ENVOYE = { "content-type": "application/json" };
const envoyer = (route: string, corps: unknown, method = "POST") =>
  demander(route, { method, headers: JSON_ENVOYE, body: JSON.stringify(corps) });
const lire = async <T>(r: Promise<Response>): Promise<T> => (await r).json() as Promise<T>;
const rien = async (r: Promise<Response>): Promise<void> => void (await r);

const c = encodeURIComponent;
const deVersion = (nom: string, empreinte: string, reste = "") => `/api/plugins/${c(nom)}/${c(empreinte)}${reste}`;
const duProjet = (projet: string, nom?: string) => `/api/projects/${c(projet)}/plugins${nom === undefined ? "" : `/${c(nom)}`}`;

export const pluginsApi = {
  lister: () => lire<{ plugins: Vu[]; proposes: Propose[] }>(demander("/api/plugins")),
  /** Télécharge un plugin proposé et le met de côté, à installer. */
  proposer: (nom: string, signal?: AbortSignal) => lire<Examen>(demander(`/api/plugins/proposes/${c(nom)}`, { method: "POST", signal })),
  /** Les cartes de plugin qui ouvrent ce fichier du projet. */
  ouvrir: async (projet: string, chemin: string) =>
    (await lire<{ avec: Avec[] }>(demander(`${duProjet(projet, "ouvrir")}?chemin=${c(chemin)}`))).avec,
  examiner: (fichier: File) =>
    lire<Examen>(demander("/api/plugins/examiner", { method: "POST", headers: { "content-type": "application/octet-stream" }, body: fichier })),
  adresse: (adresse: string) => lire<Examen>(envoyer("/api/plugins/adresse", { adresse })),
  dossier: (chemin: string) => lire<Examen>(envoyer("/api/plugins/dossier", { chemin })),
  /** Avec un projet, il y est aussitôt allumé ; sinon il reste éteint partout. */
  installer: (empreinte: string, projet?: string) => lire<Vu>(envoyer("/api/plugins/installer", { empreinte, projet })),
  /** Oublie un paquet examiné. */
  oublier: (empreinte: string) => rien(demander(`/api/plugins/attente/${c(empreinte)}`, { method: "DELETE" })),
  retirer: (nom: string, empreinte: string) => rien(demander(deVersion(nom, empreinte), { method: "DELETE" })),
  partout: (nom: string, empreinte: string | null) => rien(envoyer(`/api/plugins/${c(nom)}/partout`, { empreinte }, "PUT")),
  /** Ajoute ses rôles aux réglages ; rend ceux qui n'y étaient pas. */
  roles: async (nom: string, empreinte: string) =>
    (await lire<{ ajoutes: string[] }>(demander(deVersion(nom, empreinte, "/roles"), { method: "POST" }))).ajoutes,
  duProjet: async (projet: string) => (await lire<{ plugins: DuProjet[] }>(demander(duProjet(projet)))).plugins,
  regler: (projet: string, nom: string, d: { allume: boolean; empreinte?: string }) => rien(envoyer(duProjet(projet, nom), d, "PUT")),
  /** Le projet n'en dit plus rien : il suit « Dans tous les projets ». */
  suivre: (projet: string, nom: string) => rien(demander(duProjet(projet, nom), { method: "DELETE" })),
};

export const adresseIcone = (f: Pick<Fiche, "nom" | "empreinte">): string => `${deVersion(f.nom, f.empreinte, "/icone")}?token=${sessionToken()}`;

/** Un site écrit par l'auteur du plugin : on n'y mène que par https. */
export const adresseSure = (site: string): string | null => (site.startsWith("https://") ? site : null);

// ---- D'une fenêtre à l'autre --------------------------------------------------

const CHANGES = "binome:plugins";
/** Demande à la page du projet d'ouvrir ses réglages à « Plugins ». */
export const OUVRIR_PLUGINS = "binome:ouvrir-plugins";

/** Un plugin a été installé, retiré, allumé ou éteint : les cartes et la
 * liste des modèles se relisent. */
export const signalerPlugins = () => void window.dispatchEvent(new Event(CHANGES));
export function surPlugins(f: () => void): () => void {
  window.addEventListener(CHANGES, f);
  return () => window.removeEventListener(CHANGES, f);
}

// ---- Ce qu'on en dit ----------------------------------------------------------

const duGenre = (f: Fiche, genre: string) => f.modeles.filter((m) => m.genre === genre);

export function direContenu(f: Fiche): string {
  return (
    [
      duGenre(f, "carte").length && trn(duGenre(f, "carte").length, "{n} carte", "{n} cartes"),
      duGenre(f, "canevas").length && trn(duGenre(f, "canevas").length, "{n} canevas", "{n} canevas"),
      duGenre(f, "flux").length && trn(duGenre(f, "flux").length, "{n} flux", "{n} flux"),
      f.roles.length && trn(f.roles.length, "{n} rôle", "{n} rôles"),
      f.methodes.length && trn(f.methodes.length, "{n} méthode", "{n} méthodes"),
      f.serveurs.length && trn(f.serveurs.length, "{n} serveur MCP", "{n} serveurs MCP"),
      f.fichiers && trn(f.fichiers, "{n} fichier", "{n} fichiers"),
    ]
      .filter(Boolean)
      .join(", ") || tr("Rien que Binome sache utiliser")
  );
}

/** Chaque chose par son nom, genre par genre ; sans les genres vides. */
export function listerContenu(f: Fiche): { titre: string; noms: string[] }[] {
  const modeles = (genre: string) => duGenre(f, genre).map((m) => (m.description ? `${m.nom} : ${m.description}` : m.nom));
  return [
    { titre: tr("Cartes"), noms: modeles("carte") },
    { titre: tr("Canevas"), noms: modeles("canevas") },
    { titre: tr("Flux"), noms: modeles("flux") },
    { titre: tr("Rôles"), noms: f.roles },
    { titre: tr("Méthodes, pas encore données aux agents"), noms: f.methodes },
    { titre: tr("Outils pour les agents (serveurs MCP), dans leur conteneur"), noms: f.serveurs },
  ].filter((g) => g.noms.length > 0);
}

export const RIEN_DE_PLUS = tr("Ses cartes ne demandent rien de plus que les autres.");

export function direDeja(d: Examen["deja"]): string {
  if (d === "identique") return tr("Déjà installé, à l'identique.");
  if (d === "autre-version") return tr("Une autre version est installée : elle reste, et les projets qui s'en servent ne changent pas.");
  if (d === "autre-contenu") return tr("Installé dans la même version, avec un autre contenu. Les deux peuvent rester, mais demande-toi d'où vient celui-ci.");
  if (d === "remplace")
    return tr("Remplace la version installée, partout où elle sert. L'ancienne reste : les réglages d'un projet permettent d'y revenir.");
  return "";
}

/** Pourquoi une mise à jour n'est pas venue seule. */
export const direEnPlus = (p: Propose): string | null =>
  p.enPlus.length > 0 ? tr("Nouvelle version, en attente de ton accord : elle demande plus que celle que tu as. {enPlus}", { enPlus: p.enPlus.join(" · ") }) : null;

/** La version que Binome met à jour : la dernière installée d'un plugin de son catalogue. */
export const seMetAJour = (v: Vu, installes: Vu[]): boolean => v.suivi && versionsDe(installes, v.nom)[0]?.empreinte === v.empreinte;

export function direProjets(projets: Vu["projets"]): string {
  if (projets.length === 0) return tr("Aucun projet ne s'en sert");
  return trn(projets.length, "Projet : {noms}", "Projets : {noms}", { noms: projets.map((p) => p.nom).join(", ") });
}

/** Pourquoi une carte ne se montre pas, et ce qu'on peut y faire. */
export function direManquant(etat: Exclude<PluginDeCarte["etat"], "pret">): string {
  const raison = {
    eteint: tr("Il est éteint dans ce projet."),
    "en-attente": tr("Il est arrivé avec le projet et attend ton accord pour s'installer."),
    absent: tr("Il n'est pas installé sur ce PC : il faut son fichier ou son adresse."),
  }[etat];
  return tr("{raison} La carte garde son contenu.", { raison });
}

/** Sa version ; avec le début de son empreinte quand deux contenus la portent. */
export function nomVersion(v: Vu, installes: Vu[]): string {
  const jumeau = installes.some((x) => x.nom === v.nom && x.version === v.version && x.empreinte !== v.empreinte);
  return jumeau ? `${v.version} (${v.empreinte.slice(0, 8)})` : v.version;
}

/** Ses versions installées, la dernière arrivée d'abord. */
export const versionsDe = (installes: Vu[], nom: string): Vu[] =>
  installes.filter((v) => v.nom === nom).sort((a, b) => b.le.localeCompare(a.le));

/** Une ligne des réglages d'un projet ; `dit` : le projet en parle déjà. */
export interface LignePlugin extends DuProjet {
  dit: boolean;
}

/** Les plugins du projet, puis, dans l'ordre du moteur (par nom), ceux qu'il pourrait allumer. */
export function lignesDuProjet(siens: DuProjet[], installes: Vu[]): LignePlugin[] {
  const autres = [...new Set(installes.map((v) => v.nom))].filter((nom) => !siens.some((d) => d.nom === nom));
  return [
    ...siens.map((d) => ({ ...d, fiche: d.fiche ?? installes.find((v) => v.empreinte === d.empreinte), dit: true })),
    ...autres.map((nom) => {
      const versions = versionsDe(installes, nom);
      const fiche = versions.find((v) => v.partout) ?? versions[0];
      const { version, empreinte, partout } = fiche;
      return { nom, version, empreinte, allume: partout, herite: partout, utilise: false, etat: "pret" as const, fiche, dit: false };
    }),
  ];
}

/** Ceux d'un projet reçu qui attendent un accord. */
export const enAttente = (l: DuProjet[]): Fiche[] => l.flatMap((d) => (d.etat === "en-attente" && d.fiche ? [d.fiche] : []));

/** Ceux qu'un export peut emporter. */
export const emportables = (l: DuProjet[]): Fiche[] => l.flatMap((d) => (d.utilise && d.etat === "pret" && d.fiche ? [d.fiche] : []));
export const cocheesAuDepart = (l: Fiche[]): string[] => l.filter((f) => f.redistribuable).map((f) => f.nom);

/** Pourquoi un export ne l'emporte pas ; `null` : il peut. */
export function pourquoiPas(f: Fiche): string | null {
  if (f.redistribuable) return null;
  const raison = f.licence ? tr("Sa licence ({licence}) ne permet pas de le donner", { licence: f.licence }) : tr("Il ne dit pas sa licence");
  return tr("{raison} : seuls son nom, sa version et son adresse partent avec le projet.", { raison });
}

/** Les proposés qui ne sont pas encore là. */
export const aProposer = (l: Propose[]): Propose[] => l.filter((p) => !p.installe);

/** « Ouvrir avec… » : son nom, et ce qu'il faut télécharger d'abord. */
export function direOuvrir(a: Avec): string {
  if (a.etat !== "a-telecharger") return a.titre;
  return a.poids ? tr("{titre} ({taille} à télécharger)", { titre: a.titre, taille: direTaille(a.poids) }) : tr("{titre} (à télécharger)", { titre: a.titre });
}

/** L'id d'un modèle de plugin commence par le nom du plugin. */
export const idModele = (a: Avec): string => (a.modele.includes(":") ? a.modele : `${a.plugin}:${a.modele}`);

type Elements = Record<string, { canvas: string; modele?: { id: string; niveau: string }; parametres?: unknown }>;

/** La carte de ce canevas qui a déjà ouvert ce fichier avec ce modèle. */
export const carteOuverte = (elements: Elements, canevas: string, avec: Pick<Avec, "modele" | "parametre">, chemin: string): string | undefined =>
  Object.keys(elements).find((id) => {
    const { canvas, modele, parametres } = elements[id];
    if (canvas !== canevas || modele?.niveau !== "plugin" || modele.id !== avec.modele) return false;
    const fichier = (parametres as Record<string, unknown> | undefined)?.[avec.parametre];
    return typeof fichier === "string" && propre(fichier) === propre(chemin);
  });

/** Les outils que donnent aux agents les plugins allumés : `command` est le nom
 * du plugin, le moteur garde la vraie. */
export const outilsDesPlugins = (l: DuProjet[]): (ServeurMcp & { kind: "command" })[] =>
  l
    .filter((d) => d.allume && d.etat === "pret")
    .flatMap((d) => (d.fiche?.serveurs ?? []).map((name) => ({ name, everyone: true, kind: "command", command: d.nom, args: [], env: [] })));
