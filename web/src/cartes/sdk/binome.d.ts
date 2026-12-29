// Le pont `binome` : tout ce qu'une carte peut faire. Ce fichier donne la
// complétion et la vérification dans un éditeur ; il ne s'exécute pas.
// Une promesse rejetée porte un message dans la langue de Binome, prêt à montrer.

/** Un événement reçu d'une autre carte ou d'un agent. */
export interface Evenement {
  sujet: string;
  donnees: unknown;
  de: { id: string; nom: string };
  portee: string;
  canevas?: string;
  /** En millisecondes ; toujours croissant dans un projet. */
  horodatage: number;
  /** Une question (`binome.appeler`), qui attend une réponse. */
  appel?: boolean;
}

/** Une valeur partagée entre cartes, en temps réel. */
export interface Canal {
  /** La dernière valeur, ou `undefined` tant qu'il n'y en a pas. */
  lire(): unknown;
  ecrire(valeur: unknown): void;
  /** `f` reçoit la valeur du moment, puis chaque changement ; rend de quoi se désabonner. */
  surChangement(f: (donnees: unknown, evenement?: Evenement) => void): () => void;
  fermer(): void;
}

/** La référence d'un document déposé : le type d'échange `document`, à passer
 * telle quelle dans un message ou dans l'état. */
export interface ReferenceDocument {
  /** L'empreinte du contenu. */
  document: string;
  nom: string;
  type: string;
  /** En octets. */
  taille: number;
}

/** Un canal d'octets, le même dans un back-end (docs/back-end.md § 4). Pose ses
 * fonctions aussitôt : un message reçu avant est perdu. */
export interface Tunnel {
  readonly nom: string;
  /** Un message de 16 Mio au plus. Tenue quand il est parti : en `complet`,
   * l'attendre suit le rythme de l'autre bout. Rejetée si le tunnel n'est pas ouvert. */
  envoyer(octets: ArrayBuffer | ArrayBufferView): Promise<void>;
  surMessage: ((octets: Uint8Array<ArrayBuffer>) => void) | null;
  /** Quelqu'un est en face, la première fois ou de nouveau. */
  surOuverture: (() => void) | null;
  /** Plus personne n'est en face ; le tunnel se rouvre tout seul. */
  surFermeture: (() => void) | null;
  /** Ferme pour de bon, sans appeler `surFermeture`. */
  fermer(): void;
}

export interface Theme {
  /** `encre`, `papier` ou `systeme`. */
  nom: string;
  sombre: boolean;
}

export interface Binome {
  carte: { id: string; titre: string };

  /** La langue de Binome : `"fr"`, `"en"`. La carte se recharge quand elle change. */
  langue: string;

  /** La région, pour les nombres et les dates : `n.toLocaleString(binome.region)`. */
  region: string;

  /** Le texte traduit d'après `manifeste.textes`, sinon tel quel ; `{nom}` y
   * prend une valeur : `binome.texte("Pièce {n}", { n: 3 })`. */
  texte(texte: string, valeurs?: Record<string, string | number | null | undefined>): string;

  /** Un texte accordé avec `n`, que `{n}` écrit à la façon de la région :
   * `binome.accord(n, "{n} pièce", "{n} pièces")`. */
  accord(n: number, un: string, plusieurs: string, valeurs?: Record<string, string | number | null | undefined>): string;

  /** L'état de la carte : gardé dans le projet, vu par tous et par les agents.
   * Une clé de 1 à 200 caractères, une valeur JSON de 64 Kio au plus. */
  etat: {
    /** Tout l'état (une copie), ou la valeur d'une clé. */
    lire(cle?: string): unknown;
    /** `null` ou `undefined` retire la clé. */
    ecrire(cle: string, valeur: unknown): Promise<unknown>;
    /** À chaque changement, d'où qu'il vienne ; rend de quoi se désabonner. */
    surChangement(f: (etat: Record<string, unknown>) => void): () => void;
  };

  /** Les réglages déclarés dans `parametres` ; la carte se recharge quand ils changent. */
  parametres: { lire(nom?: string): unknown };

  /** Les éléments du canevas nommés dans `manifeste.lit` ou `manifeste.modifie`. */
  canevas: {
    lire(id: string): Promise<unknown>;
    /** `texte`, `x`, `y`, `largeur`, `hauteur` : l'humain peut avoir à approuver. */
    modifier(id: string, champs: Record<string, unknown>): Promise<unknown>;
  };

  /** Envoie un message à un agent (celui de la carte par défaut). */
  demander(question: string, agent?: string): Promise<unknown>;

  /** Redimensionne la carte : 120 à 4000 × 60 à 4000 pixels. */
  taille(largeur: number, hauteur: number): Promise<unknown>;

  /** `true` tant qu'un travail n'est pas enregistré : rien ne le perd sans demander. */
  travail(enCours: boolean): void;
  /** Ouvre les réglages de la carte : pour une carte à qui il manque un réglage. */
  reglages(): Promise<unknown>;

  theme: Theme & {
    /** La valeur d'un jeton (`"accent-surface"`, `"text"`), pour un canvas ou un graphique. */
    couleur(jeton: string): string;
    surChangement(f: (theme: Theme) => void): () => void;
  };

  /** Publie un événement ; le sujet est dans `manifeste.publie`. `portee` :
   * `"canevas"`, `"projet"` ou l'id d'un canevas. */
  emettre(sujet: string, donnees?: unknown, portee?: string): Promise<unknown>;

  /** S'abonne à un sujet de `manifeste.ecoute` : d'abord la dernière valeur
   * connue, puis chaque événement ; rend de quoi se désabonner. */
  ecouter(sujet: string, f: (donnees: unknown, evenement: Evenement) => void): Promise<() => void>;

  /** Les derniers événements d'un sujet (100 par défaut), le plus ancien d'abord. */
  historique(sujet: string, nombre?: number): Promise<Evenement[]>;

  /** Une valeur partagée : le sujet est dans `publie`, `ecoute`, ou les deux. */
  canal(sujet: string, portee?: string): Canal;

  /** Pose une question aux cartes qui répondent au sujet ; `delai` en
   * millisecondes (10 s par défaut). */
  appeler(sujet: string, donnees?: unknown, options?: { delai?: number; portee?: string }): Promise<unknown>;

  /** Répond aux questions d'un sujet : la valeur (ou la promesse) que rend `f`. */
  repondre(sujet: string, f: (donnees: unknown, evenement: Evenement) => unknown): Promise<() => void>;

  /** Le back-end de la carte : son programme Python ou JavaScript, dans son
   * conteneur (`manifeste.backend`, docs/back-end.md). `appeler` attend la réponse
   * de la fonction déclarée par `repondre_a(nom)` ; `delai` en millisecondes. */
  backend: { appeler(nom: string, donnees?: unknown, options?: { delai?: number }): Promise<unknown> };
  /** Un canal d'octets nommé dans `manifeste.tunnels`, vers le back-end de la
   * carte, ou vers les autres cartes pour `projet/…` et `canevas/…`. */
  tunnel(nom: string): Tunnel;

  /** Lance un flux nommé dans `manifeste.flux` et rend son résultat. */
  flux: { lancer(nom: string, entree?: unknown): Promise<unknown> };

  /** Les fonctions que le module Rust de la carte rend avec `binome::exporter!`
   * (docs/rust.md) : chacune prend une valeur JSON, et rend une valeur JSON ou
   * un tableau de nombres (Float64Array, Float32Array, Uint8Array). */
  rust(): Promise<Record<string, (argument?: unknown) => any>>;

  /** Le plugin dont vient la carte (docs/plugins.md § 3) ; `null` sans plugin. */
  plugin: {
    nom: string;
    /** L'adresse d'un fichier de son dossier `fichiers/`, pour `import()`,
     * `fetch`, `<img>` ou une police : `adresse("app.js")`. */
    adresse(chemin: string): string;
  } | null;

  /** Garde une note dans la mémoire du projet (`manifeste.memoire`), ou corrige
   * celle de cet `id` ; rend `{ id }`. */
  memoire: { retenir(note: { titre: string; texte: string; id?: string }): Promise<unknown> };

  /** Les fichiers du projet : motifs de `manifeste.fichiers` (lire) et
   * `manifeste.fichiersEcrits` (écrire). */
  fichiers: {
    /** Un texte, ou un ArrayBuffer pour un binaire. */
    lire(chemin: string): Promise<string | ArrayBuffer>;
    /** Une adresse pour `<img>`, `<video>` ou une bibliothèque. */
    url(chemin: string): Promise<string>;
    lister(motif: string): Promise<{ chemin: string; taille: number }[]>;
    surChangement(motif: string, f: (changements: { chemin: string; existe: boolean }[]) => void): Promise<() => void>;
    ecrire(chemin: string, contenu: string | ArrayBuffer | ArrayBufferView): Promise<unknown>;
  };

  /** Les gros contenus (tableur, PDF, image, son) que les cartes se passent.
   * Un document que rien ne cite plus (l'état d'une carte, la dernière valeur
   * d'un sujet, un message) s'efface après un jour. */
  documents: {
    /** Dépose un contenu, 512 Mio au plus ; `nom` et `type` d'un `File` par défaut. */
    deposer(
      contenu: string | Blob | ArrayBuffer | ArrayBufferView,
      options?: { nom?: string; type?: string },
    ): Promise<ReferenceDocument>;
    lire(reference: ReferenceDocument): Promise<ArrayBuffer>;
    /** Une adresse pour `<img>`, `<audio>` ou `<video>`. */
    url(reference: ReferenceDocument): Promise<string>;
  };
}

declare global {
  const binome: Binome;
}
