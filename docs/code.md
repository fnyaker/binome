# Code et Git (chantier 7)

L'humain voit en direct ce que les agents changent dans les fichiers, revient
en arrière, modifie lui-même, propose, cite, commente, puis commite et pousse.
Tout se passe dans une carte « Code » du canevas (modèle `code`, manifeste
`{ "code": true }`, comme l'Aperçu : l'interface la dessine elle-même).

## 1. Ce que montre la carte

Cinq onglets à gauche, le contenu à droite (sur téléphone : l'un, puis l'autre,
avec le bouton retour).

| Onglet | Contenu |
| --- | --- |
| Fichiers | l'arbre du dossier de travail et des dossiers supplémentaires, dossier par dossier ; recherche par nom et dans le texte ; créer, renommer, supprimer |
| Changements | les versions, la plus récente en haut : « Assistant, 14:32, 3 fichiers, +40 −12 », « Toi », « Hors de Binome » ; une version s'ouvre sur ses fichiers et leurs différences |
| Copies | le travail des agents qui ont leur propre copie des fichiers, à relire et à reprendre (voir [copies.md](copies.md)) |
| Git | la branche, les fichiers modifiés depuis le dernier commit, le message, « Commiter », « Récupérer », « Pousser », les derniers commits |
| GitHub | les demandes de fusion du dépôt : les ouvrir, les relire ligne à ligne, voir leurs tests, les faire corriger, les fusionner (§ 7) |

- **En direct.** Un fichier ouvert suit le disque. « Suivre » (allumé au
  départ) ouvre le fichier que l'agent vient de changer, sauf si l'humain a une
  modification non enregistrée. Dans le fil, un fichier touché par un outil
  s'ouvre dans la carte d'un clic.
- **Avec les autres cartes.** Elle écoute et publie `projet/fichier` (type `fichier`, voir
  [echanges.md](echanges.md) § 5) : une carte ou un agent peut y montrer un fichier à une
  ligne, et sait lequel l'humain ouvre.
- **Vide.** Dossier vide : « Demander à un agent » ou « Créer un fichier ».
  Aucun changement : dit ce qui s'y rangera. Pas de dépôt Git : « Créer le dépôt ».
- Ce que `.gitignore` écarte ne se montre pas ; un binaire ou un fichier de
  plus de 1 Mio se liste sans s'ouvrir (une image s'affiche).

## 2. Versions

Binome garde lui-même l'avant et l'après de chaque fichier changé, sans Git et
sans toucher au dépôt du projet : `<projet>/versions/` (contenus compressés,
rangés par empreinte SHA-256, et `versions.sqlite`). Le dossier n'entre pas
dans les sauvegardes.

- **Quand.** Au début d'un tour, ce qui a changé depuis la dernière mesure
  devient une version « Hors de Binome ». À la fin du tour (réussi, arrêté ou
  en erreur), ce qui a changé devient une version de l'agent, liée à son
  message. Un enregistrement de l'humain est une version à lui ; deux à moins
  de deux minutes, sur le même fichier, n'en font qu'une.
- **À qui.** Un seul agent au travail : à lui. Plusieurs : à celui dont un outil a
  cité le fichier (`locations` et `diff` d'ACP) ; sinon l'auteur est
  « Plusieurs agents ».
- **Quoi.** Les fichiers du dossier de travail et des dossiers en écriture,
  hors `.gitignore`, `.git` et dossiers fabriqués (`node_modules`, `target`…).
  Au-delà de 1 Mio, ou binaire au-delà de 5 Mio : le changement se note, pas le contenu.
  La première mesure d'un dossier retient ce qui s'y trouve sans rien annoncer.
- **Vite.** Un fichier de même taille et de même date n'est pas relu. Un tour attend une
  mesure trois secondes au plus ; elle finit derrière lui.
- **Revenir.** « Annuler cette version » remet l'avant de chaque fichier, ou d'un
  seul. Un fichier changé depuis est fusionné ; si la fusion a un conflit, il
  est laissé tel quel et la carte le dit. Un retour est lui-même une version,
  donc s'annule. « Annuler ce changement » de l'Aperçu fait ce retour pour le
  dernier tour de l'agent, et le prévient.
- **Place.** `codeHistory` (Mo, défaut 300, `0` : ne rien garder), application puis
  projet. Les plus anciennes partent d'abord.

## 3. Modifier, proposer, citer, commenter

- **Modifier.** L'humain écrit et enregistre (Ctrl+S). Si le fichier a changé entre-temps, le
  moteur fusionne à trois ; en cas de conflit, la carte montre les deux et
  l'humain choisit. Au tour suivant, chaque agent reçoit la liste des fichiers
  que l'humain a changés depuis son dernier tour.
- **Proposer.** Au lieu d'enregistrer : « Proposer à… » envoie la différence et un
  mot à un agent. Il répond par `repondre_proposition { id, decision:
  "appliquer" | "refuser", message? }` ; appliquée, c'est Binome qui fusionne.
  La proposition garde son état (en attente, appliquée, refusée, retirée). En conflit avec
  ce qui a changé depuis, elle reste en attente et l'agent sait pourquoi. Appliquée, c'est une
  version au nom de l'humain.
- **Outils des agents.** `reserver_fichier` et `liberer_fichier` (voir [reserves.md](reserves.md)), `fichiers_modifies_par_humain` (la liste donnée au début du tour),
  `propositions` (celles qui attendent sa réponse), `repondre_proposition`.
- **Revoir.** Dans une différence, chaque bloc se garde ou se rejette ; un rejet remet
  l'avant de ce bloc.
- **Citer.** Des lignes choisies, « Citer dans le fil » : une pastille
  `src/a.rs:L10-24` se joint au message, avec le passage.
- **Commenter.** Un mot sur des lignes part, avec le passage, au dernier agent qui a changé
  le fichier (ou à l'agent choisi).

## 4. Git

Un agent peut écrire dans `.git` : la configuration et les crochets d'un dépôt
lancent des programmes. **Git ne tourne donc jamais sur le PC dans le dossier
du projet quand les agents sont en conteneur** : il tourne dans un conteneur du
projet, sans réseau, comme une recette. Sans conteneur, l'agent a déjà les
droits de l'humain : Git tourne sur le PC. Un seul agent en conteneur suffit pour
que Git y soit aussi ; sans moteur de conteneurs, c'est une erreur, jamais un
repli sur le PC. Un dépôt plus haut que le dossier de travail est ignoré.

- **Commiter** : l'humain choisit les fichiers et écrit le message. Auteur : celui du
  projet, sinon celui de l'application (`gitIdentity`, voir [securite.md](securite.md) § 1),
  sinon celui du Git du PC. S'il manque, la carte le demande au moment de commiter ;
  « Changer » en donne un autre, pour ce projet seulement si on le coche. Binome
  ne change jamais la configuration de Git. Un commit demandé par un agent ajoute `Co-authored-by: <agent> <agent@binome.local>`.
- **Pousser** : les accès sont sur le PC, pas dans le conteneur. Le conteneur rend un
  paquet (`git bundle`) des commits ; Binome l'ouvre dans un dépôt nu à lui, vide de
  toute configuration du projet, et pousse de là. Seules les adresses `https://`,
  `ssh://` et `utilisateur@hôte:chemin` sont admises. Jamais de `--force`.
  Une adresse donnée s'écrit dans le dépôt après un envoi réussi seulement.
  Les objets Git LFS ne partent pas.
- **Récupérer** : le chemin inverse, avec les mêmes accès et les mêmes adresses. Binome
  reçoit les commits dans son dépôt nu, les range dans celui du projet, puis avance la
  branche **en ligne droite seulement** (`--ff-only`). « Regarder s'il y a du neuf »
  compte sans toucher aux fichiers ; Binome ne regarde jamais de lui-même, `retard`
  date donc du dernier regard. Un fichier pas encore commité qui serait écrasé, même
  ignoré par Git : refus, et la carte le nomme. Si chacun a avancé de son côté, rien
  ne bouge et la carte propose de confier la fusion à un agent.
- **Agents.** Outils `commiter { message, fichiers? }`, `pousser { }` et `recuperer { }`. Approbations
  `commit`, `push` et `pull`, « demander à chaque fois » par défaut : la carte dit les fichiers et le
  message, ou l'adresse, la branche et les commits. La consigne dit de passer
  par eux. `pousser` est refusé tant que les tests de la dernière version montrée tournent,
  ou s'ils ont échoué (voir [apercu.md](apercu.md) § 6).

## 5. API

Sous `/api/projects/{id}/code`. JSON camelCase ; une erreur est un texte français.
Un `chemin` suit `binome_core::fichiers::Chemin` (`src/a.rs`, `/dossiers/Docs/b.md`).

```ts
type Auteur = { sorte: "agent" | "humain" | "dehors"; id: string | null; nom: string };
type Genre = "cree" | "modifie" | "supprime";
type Changement = { chemin: string; genre: Genre; plus: number; moins: number; garde: boolean };
type Version = { id: number; quand: string; auteur: Auteur; message: string | null; titre: string; fichiers: Changement[] };
type Entree = { nom: string; chemin: string; dossier: boolean; ecriture: boolean; taille: number; sorte: "texte" | "image" | "binaire" | "gros" | null };
type Fichier = { chemin: string; texte: string | null; empreinte: string; ecriture: boolean; sorte: Entree["sorte"]; dernier: Auteur | null };
type Paire = { avant: string | null; apres: string | null; garde: boolean };
type Proposition = { id: number; chemin: string; commentaire: string; agent: string; etat: "attente" | "appliquee" | "refusee" | "retiree"; reponse: string | null; quand: string; plus: number; moins: number };
type EtatGit = {
  etat: "absent" | "pret" | "erreur"; raison: string | null;
  branche: string | null; branches: string[];
  distant: { nom: string; adresse: string } | null; avance: number; retard: number;
  suivie: string | null; // la branche distante suivie, « origin/main »
  fichiers: { chemin: string; genre: Genre | "renomme" | "conflit"; de: string | null }[];
  commits: { id: string; titre: string; auteur: string; quand: string; pousse: boolean }[];
  identite: { nom: string; email: string } | null;
};
```

| Route | Rôle |
| --- | --- |
| `GET dossier?chemin=` | `{ entrees: Entree[], tronque: boolean }` (racine : chemin vide ; elle liste aussi les dossiers supplémentaires, `/dossiers/<nom>`) |
| `GET fichier?chemin=` | `Fichier` (un SVG : sorte `image`, avec son texte) |
| `GET image?chemin=` | les octets d'une image, 5 Mio au plus (400 si ce n'en est pas une) ; `?token=` pour `<img>` |
| `PUT fichier` `{ chemin, texte, base: { texte, empreinte } \| null, nom }` | `{ empreinte, texte? }` (`texte` : le résultat, s'il a fallu fusionner) ; 409 `{ disque: Fichier, fusion: { texte, conflits: number } }` ; `base: null` : création, 409 s'il existe ; supprimé entre-temps : 409 où `disque` a `texte: null` et `empreinte: ""` ; 413 au-delà de 1 Mio |
| `POST renommer` `{ de, vers, nom }`, `DELETE fichier?chemin=&nom=` | rien (204). Un fichier ou un dossier entier. Renommer reste dans la même racine et ne remplace jamais (409, un texte) ; un dossier qui contient des fichiers que la carte ne montre pas ne se supprime pas (400) |
| `GET chercher?q=&casse=` | `{ noms: string[], lignes: { chemin, ligne, texte }[], tronque }` (500 au plus) |
| `GET versions?chemin=&avant=&limite=` | `Version[]` (`avant` : id, pour la suite) |
| `GET versions/{v}/fichier?chemin=` | `Paire` |
| `POST versions/{v}/annuler` `{ chemins: string[] \| null, nom }` | `{ faits: string[], refuses: { chemin, raison }[] }` |
| `GET propositions`, `POST propositions` `{ chemin, base, texte, commentaire, agent, nom }`, `DELETE propositions/{p}` | `Proposition[]`, `Proposition`, rien (en attente : retirée ; sinon effacée de la liste) |
| `GET git` | `EtatGit` |
| `GET git/fichier?chemin=` | `Paire` (dernier commit, disque) |
| `GET git/commits/{id}` | `{ message, fichiers: Changement[] }` |
| `GET git/commits/{id}/fichier?chemin=` | `Paire` |
| `POST git/depot`, `POST git/branche` `{ nom, creer }` | `EtatGit` |
| `POST git/commit` `{ message, chemins, identite?: { nom, email, projet } }`, `POST git/pousser` `{ adresse? }` | `EtatGit` |
| `POST git/recuperer` `{ regarder }` | `{ etat: EtatGit, neufs: number }` ; 409, un texte, si les histoires ont divergé |

Un projet archivé se lit mais ne s'écrit pas : 403, et `ecriture` vaut `false`. `.git` ne se
lit ni ne s'écrit par ces routes ; un lien qui mène hors du projet non plus (403). Un fichier
que `.gitignore` écarte s'ouvre et s'enregistre par son chemin, sans version.

WebSocket, moteur → clients : `{ type: "code", fichiers: string[] | null, versions: boolean, git: boolean, propositions: boolean }`
(`fichiers` : ce qui a changé sur le disque, `null` : beaucoup, tout relire). La
surveillance ne tourne que si une carte Code existe ou qu'une version se mesure.

L'activité d'un outil gagne `files: string[]` (absent : aucun) : les fichiers qu'il a cités.
Un `ContextItem` gagne la sorte `code` (`id` et `title` : `src/a.rs:L10-24`, le passage dans son texte).

## 6. Diagnostics

Coupé par défaut. « Diagnostics du code » (`codeDiagnostics`, application ou projet) fait relire
le fichier ouvert par un serveur de langage **déjà installé** ; Binome n'en installe aucun.

| Langage | Serveur, le premier trouvé |
| --- | --- |
| Rust | `rust-analyzer` |
| Python | `pyright-langserver`, `basedpyright-langserver`, `pylsp` |
| TypeScript, JavaScript | `typescript-language-server` |

- **Dans la carte.** Les passages se soulignent ; sous l'éditeur, un bilan s'ouvre en liste, et chaque
  ligne y mène. C'est le fichier enregistré qui est relu, pas ce qui se tape. S'il manque un serveur ou
  s'il tombe, la raison s'affiche avec « Réessayer ».
- **Pour les agents.** L'outil `diagnostics { chemin }` rend les mêmes remarques. Comme il lance un
  programme, la demande du harness reste. Un agent dans sa copie ne l'a pas : le serveur lit le projet.
- **Où il tourne.** Comme Git (§ 4) : dès qu'un agent est en conteneur, dans l'image des recettes, sans
  réseau et sans pouvoir écrire dans le projet ; les paquets se demandent dans `.binome/recettes.json`
  (`paquets: ["python3-pylsp"]`). Sinon sur le PC, avec les droits de l'humain ; il est cherché dans son
  `PATH`, puis dans `node_modules/.bin` et `.venv/bin` du projet.
- **Combien.** Un serveur par langage, lancé à la première demande, arrêté après cinq minutes sans
  demande, à l'arrêt d'urgence, à l'archivage et quand le réglage se coupe. Au-delà de 2 Gio, il est
  arrêté. Tombé, il ne repart pas avant une minute.
- **Rust.** `rust-analyzer` ne compile pas, ne lance ni `build.rs` ni macro procédurale : il voit moins
  que `cargo check`.

`GET code/diagnostics?chemin=` → `{ chemin, etat, raison, empreinte, constats }`, où `etat` vaut
`coupe`, `sans` (pas ce langage, ou hors du projet), `absent`, `erreur`, `analyse` (à redemander) ou
`pret`, et un constat `{ ligne, colonne, finLigne, finColonne, gravite, texte, source }` (à partir de 1 ;
200 au plus). Moteur : `crates/binome-server/src/langages/`.

Pas fait : aller à la définition, compléter, corriger d'un geste.

## 7. Demandes de fusion sur GitHub

L'onglet « GitHub » mène une demande de bout en bout, téléphone compris : l'ouvrir, la relire, la faire
corriger par un agent, la fusionner. Il s'adresse au dépôt de github.com que nomme le distant du projet.

- **Relier.** Une fois pour tous les projets : « Relier avec l'accès de ce PC » reprend celui de GitHub
  CLI (`gh auth token`) ou de Git (`git credential fill`) ; sinon un jeton se colle, et la page de GitHub
  qui le crée s'ouvre déjà remplie avec les seuls droits utiles (`contents` et `pull_requests` en
  écriture, `actions` et `statuses` en lecture). L'accès est essayé, puis gardé dans le coffre
  ([securite.md](securite.md) § 7). Il sert aussi à récupérer et pousser en `https://` vers github.com.
- **Ouvrir.** Depuis la branche du projet, poussée au passage. Le titre part du dernier commit ; ce qui
  n'est pas commité est annoncé. Sur la branche principale, l'onglet dit comment en créer une.
- **Relire.** Un fichier s'ouvre avec les remarques sous leurs lignes. Une remarque écrite attend dans ce
  navigateur ; toutes partent ensemble, avec l'avis : commenter, approuver, demander des changements.
  Tant qu'il en reste, les fichiers se montrent tels qu'on les a lus, même si la demande avance.
- **Tests.** Ceux du dernier commit, les échecs d'abord. Ceux de GitHub Actions s'ouvrent sur la fin de
  leur journal. L'onglet se relit seul, toutes les 20 s quand des tests tournent, sinon chaque minute,
  et jamais page cachée.
- **Faire corriger.** Met le projet sur la branche de la demande, à jour, puis confie à un agent, dans le
  fil, les remarques pas réglées, les tests en échec avec la fin de trois journaux au plus, et les conflits
  (l'autre branche est déjà récupérée). L'agent se sert de ses outils `commiter` et `pousser`, avec leurs
  accords habituels.
- **Fusionner.** Seulement ce qu'on a lu : un commit arrivé depuis fait refuser la fusion. La façon de
  fusionner se retient ; effacer la branche se demande chaque fois. Fermer sans fusionner s'annule.

L'accès ne sort jamais du moteur : ni la page, ni les agents, ni le journal ne le voient.

Routes, sous `/api/projects/{id}/code/github` (424 : l'accès est à relier) :

| Route | Rend |
| --- | --- |
| `POST`, `DELETE /api/github/connexion` `{ jeton? }` | `{ compte }` |
| `GET` (la racine) | `{ depot: { proprietaire, nom } \| null, relie, compte }` |
| `GET {propriétaire}/{nom}/bases` | les branches qui peuvent recevoir, la principale d'abord |
| `GET`, `POST …/demandes` `?fermees=`, `{ titre, corps, de, vers, brouillon }` | les demandes ; la neuve |
| `GET …/demandes/{n}` | la demande, ses fichiers, ses tests, ses remarques, sa conversation |
| `GET …/demandes/{n}/fichier?chemin=&de=&base=&tete=` | `Paire` |
| `POST …/demandes/{n}/relecture` `{ verdict, texte, tete, remarques }` | rien |
| `POST …/demandes/{n}/fusionner` `{ methode, tete, effacerBranche }` | `{ avis }` : pourquoi la branche est restée |
| `POST …/demandes/{n}/prete`, `…/mettre-a-jour` `{ tete }`, `…/fermer` `{ fermee }` | rien |
| `POST …/demandes/{n}/branche` `{ nom, aussi? }` | rien ; met le projet sur cette branche |
| `POST …/fils/{fil}/repondre` `{ texte }`, `…/regler` `{ regle }` | rien |
| `GET …/tests/{travail}/journal` | la fin utile du journal, en texte |

Limites : pas de remarque sur une ligne supprimée ; 300 fichiers, remarques ou messages au plus ; la
branche d'une copie du dépôt chez quelqu'un d'autre se relit et se fusionne, sans s'y faire corriger. Un
jeton à droits choisis ne voit que les tests de GitHub Actions et les états, faute d'un droit que GitHub
n'offre pas. Pas fait : relancer un test, fusionner dès que les tests passent, GitHub Enterprise, GitLab.
Moteur : `crates/binome-server/src/github/` et `src/connexions/`.
