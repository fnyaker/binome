# Dossiers supplémentaires et dossier de travail

L'humain donne aux agents l'accès à d'autres dossiers de son PC, **en lecture
seule par défaut**, et choisit le dossier de travail de chaque projet. Dans un
conteneur (voir [conteneurs.md](conteneurs.md)), ces droits sont imposés par le
montage ; sur le PC, sans conteneur, ils ne peuvent pas l'être.

## Modèle

Un dossier supplémentaire est `{ path, name, write }` :

| Champ | Rôle |
| --- | --- |
| `path` | chemin absolu sur le PC, enregistré **normalisé** (liens symboliques et `..` résolus) |
| `name` | nom court, unique, qui donne le point de montage `/dossiers/<name>` |
| `write` | `false` (défaut) : lecture seule ; `true` : lecture et écriture |

Il existe à deux niveaux :

| Niveau | Où | Effet |
| --- | --- | --- |
| Application | `extraFolders` de `reglages.json` (Réglages, rubrique « Dossiers et sauvegardes ») | pour tous les projets |
| Projet | `extraFolders` de `project.json` (Réglages du projet, rubrique « Dossiers ») | s'ajoute à ceux de l'application ; un dossier du projet qui porte le nom d'un dossier de l'application le **remplace** dans ce projet |

Chaque agent du projet a l'option `folders` : absente (défaut), il voit **tous
les dossiers** ; une liste de noms, il ne voit que ceux-là (un nom qui n'existe
plus est ignoré). L'agent jetable d'un flux, fait d'après un agent, reprend son
option.

Le **dossier de travail** du projet (`workdir` de `project.json`) est le
dossier où l'agent travaille, monté sur `/projet` en lecture et écriture. Absent
(défaut) : `<racine des projets>/<projet>/espace-agents/`, comme avant.
Dans un fil autre que le principal, l'agent voit à sa place le dossier du fil
(voir [partage-fils.md](partage-fils.md)).
Un agent réglé sur sa propre copie voit cette copie à la place, et les dossiers
supplémentaires en lecture seule (voir [copies.md](copies.md)).

## Chemins refusés

Le moteur normalise le chemin (`canonicalize`) **avant** de le vérifier : un
lien symbolique ou un détour par `..` ne permet pas de contourner les règles.
Sont refusés :

| Chemin | Pourquoi |
| --- | --- |
| relatif, ou qui n'existe pas, ou qui n'est pas un dossier | rien à monter ; Docker créerait un dossier vide appartenant à root |
| `/` | tout le PC |
| le dossier personnel entier, ou un dossier qui le contient (`/home`) | tout ce qui appartient à l'humain |
| `~/.ssh`, `~/.gnupg` et ce qu'ils contiennent | clés et secrets |
| le dossier des projets Binome, ce qu'il contient, ou un dossier qui le contient | les autres projets, les réglages, les jetons du moteur |
| un chemin qui contient `:` | le moteur de conteneurs ne sait pas le monter (`-v hôte:conteneur`) |

Un nom est refusé s'il est vide, s'il dépasse 64 caractères, s'il commence par
un point (ce qui exclut `.` et `..`), ou s'il contient `/`, `\`, `:`, `,` ou un
caractère de contrôle. Deux dossiers d'un même niveau ne peuvent pas porter le
même nom (casse ignorée).

À l'enregistrement (`PUT /api/settings`, `PUT /api/projects/{id}/settings`),
un dossier nouveau ou dont le chemin a changé est vérifié et son chemin
normalisé ; un dossier déjà enregistré tel quel n'est pas revérifié, pour
qu'un dossier débranché (disque externe) n'empêche pas de changer un autre
réglage. Le lancement d'une session revérifie tout : un dossier devenu
invalide n'est pas monté (`lister_dossiers` dit pourquoi), un dossier de
travail devenu invalide empêche l'agent de démarrer, avec un message clair.

## Montage

Dans un conteneur, chaque dossier visible de l'agent est monté par
`-v <chemin>:/dossiers/<nom>`, suivi de :

| Cas | Options |
| --- | --- |
| lecture seule (défaut) | `:ro` |
| écriture | aucune |
| Podman, SELinux actif (`/sys/fs/selinux/enforce` existe) | `z` en plus : `:ro,z` ou `:z` |

Docker n'a pas besoin de `z` ; aujourd'hui `--security-opt label=disable`
désactive déjà le cloisonnement SELinux du conteneur, et `z` garde le montage
lisible le jour où ce réglage sera retiré (chantier 15). Le dossier de travail
reste sur `/projet`.

## Sur le PC, sans conteneur

Rien n'est imposable : l'agent a les droits de l'humain sur tout le PC. Les
réglages le disent, et la consigne donne seulement les chemins réels, avec le
droit voulu par l'humain, à respecter. Le dossier de travail est le dossier
courant de la session.

## Agent

- La consigne du premier tour liste les dossiers visibles et leur droit
  (« /dossiers/Docs (lecture seule) »).
- L'outil MCP `lister_dossiers` (sans argument) donne le dossier de travail et
  chaque dossier : nom, emplacement vu par l'agent, droit, et la raison d'un
  dossier non monté.
- Un changement (dossiers, droits, sélection de l'agent, dossier de travail)
  relance la session de l'agent à son prochain message, comme le réglage
  « Conteneurs ».

## Interface

Rubrique « Dossiers et sauvegardes » des Réglages, « Dossiers » des Réglages du projet :
ajouter (sélecteur de dossier), renommer, case « écriture », retirer. Dans les
Réglages du projet, les dossiers de l'application apparaissent comme
« hérités des réglages » (ou « remplacés par le projet ») ; dans la
fiche d'un agent, « Dossiers » choisit « Tous » (les dossiers) ou une
sélection ; « Dossier de travail » choisit un dossier ou revient à
`espace-agents`. En mode « Sur le PC, sans conteneur », la rubrique rappelle que
les droits ne sont pas imposés.

Le sélecteur parcourt le dossier personnel seulement, par l'API :

`GET /api/folders?path=<chemin absolu>` (défaut : le dossier personnel) →
`{ path, parent, refused, entries: [{ name, path, refused }] }`

- `path` est normalisé et doit être dans le dossier personnel (sinon 400) ;
  `parent` est `null` au dossier personnel ;
- `entries` : les sous-dossiers seulement (pas de fichiers), triés par nom,
  **sans les dossiers cachés** (nom commençant par un point : `.ssh`, `.gnupg`,
  `.config`…), ni les liens qui sortent du dossier personnel ; au plus 500 ;
- `refused` (le dossier ouvert et chaque entrée) : `null`, ou la raison pour
  laquelle il ne peut pas être choisi (le dossier des projets Binome, par
  exemple). Le sélecteur la montre et désactive « Choisir ce dossier ».

## Tests

| Niveau | Ce qui est vérifié |
| --- | --- |
| Unitaires (`binome-store`, `folders`) | noms, chemins refusés (liens, `..`, `/`, dossier personnel, `.ssh`, `.gnupg`, dossier des projets), normalisation, revérification des seuls dossiers changés, dossiers effectifs d'un agent |
| Unitaires (`binome-agents`, `container`) | arguments `-v` (`:ro`, `z` sous SELinux avec Podman seulement), commande `run` |
| Intégration (`binome-server`, `tests/chat.rs`) | faux `podman` et faux `docker` qui vérifient les montages, consigne, `lister_dossiers`, relance de la session, dossier de travail, sur le PC, API `GET /api/folders` et validation à l'enregistrement |
| Front (`web/src/dossiers.ts`) | noms uniques, ajout, renommage, héritage, sélection par agent |
| Navigateur (`e2e/dossiers.spec.ts`) | ajouter un dossier avec le sélecteur, case « écriture », hérité dans le projet |
