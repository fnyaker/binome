# Le conteneur d'un projet

Chaque projet a son conteneur, avec Podman dedans : ses agents, ses recettes et
ses services y tournent dans des sous-conteneurs. Un projet s'arrête, se copie
vers une autre machine et repart d'un bloc. C'est un choix, éteint par
défaut (§ 7). La crate `crates/binome-maitre` fabrique les commandes et ouvre les
conteneurs ; elle ne choisit pas la machine ([machines.md](machines.md)).

## 1. Ce qu'il faut sur la machine

| Moteur | Condition |
| --- | --- |
| Podman | 5 ou plus, sans administrateur, 65 536 identifiants dans `/etc/subuid` et `/etc/subgid` |
| Docker | 26 ou plus, sans administrateur (« rootless ») |

`machine::demander` et `machine::lire` le vérifient et disent quoi faire sinon. Un
moteur qui tourne en administrateur est refusé : le conteneur voit `/proc` en
entier (§ 2), ce qui n'est sans danger que s'il n'a pas de vrais droits.

Avec les groupes de contrôle v2, Podman 6 tourne dans le conteneur ; avec les v1,
Podman 5.8, car Podman 6 ne les accepte plus.

## 2. Comment il est enfermé

- Aucun réseau (`--network none`), jamais `--privileged`, jamais la socket d'un
  moteur, aucun appareil de la machine.
- Tous les droits retirés sauf `SETUID`, `SETGID`, `SETFCAP` et `SYS_CHROOT`, qui
  ne valent que dans l'espace du compte qui le lance.
- Son programme (`src/image/binome-maitre.sh`) crée un second espace
  d'utilisateurs, avec son réseau, ses processus et ses montages. Podman tourne
  là : il y crée des réseaux sans droit sur la machine. C'est ce qui rend le
  montage identique avec Podman et Docker.
- `/proc` est visible en entier (`unmask=ALL`, `systempaths=unconfined`) : sinon
  le noyau refuse aux sous-conteneurs un `/proc` à eux, et ils verraient les
  processus des autres.
- Avec Docker, le filtre d'appels système d'office interdit de créer un espace
  d'utilisateurs. Il est remplacé par celui de Podman, `src/image/seccomp.json`
  (projet containers-common, licence Apache 2.0), qui refuse aussi tout ce qu'il
  ne cite pas. Sans filtre serait plus simple, et moins sûr.
- Root dans un sous-conteneur est le compte de l'humain sur la machine : ce qu'un
  agent écrit dans le projet appartient à l'humain, avec Docker aussi.

## 3. Ce qui est monté

| Dans le conteneur | Quoi |
| --- | --- |
| `/projet` | le dossier du projet |
| `/dossiers/<nom>` | les dossiers confiés au projet ; en ajouter un demande de relancer |
| `/run/binome` | les sockets du filtre réseau, un sous-dossier par sous-conteneur, qui peut s'ajouter en marche |
| `/var/lib/containers` | le volume `binome-maitre-<projet>` : images, sous-conteneurs, leurs volumes |
| `/var/lib/shared` | la réserve d'images de la machine, en lecture seule, si elle est donnée |

La réserve est le volume d'un conteneur de projet qui ne sert qu'à recevoir des
images. Les projets de la machine s'en servent sans les copier. Un volume neuf
reprend l'arborescence vide que l'image a au même endroit : lue sans pouvoir y
écrire, une réserve sans ses fichiers de verrou empêcherait Podman de démarrer.

## 4. Les sous-conteneurs

`SousConteneur::pour` part d'une demande ([machines.md](machines.md)) ; le groupe,
les montages et les variables se complètent ensuite.

- **Réseau** : aucun, ou le réseau privé de son groupe. Dans un groupe, on se joint
  par le nom ; un groupe ne joint ni Internet, ni un autre groupe.
- **Sortie** : par les sockets de son propre sous-dossier, avec le programme
  `binome-relais` de son image ([conteneurs.md](conteneurs.md)). « Illimité » passe
  aussi par là : c'est le filtre, dehors, qui laisse alors tout passer. Ce qui
  n'est pas du HTTP (SSH, UDP) ne sort donc pas.
- **Une partie du projet** (`Source::PartieDuProjet`) se monte par un volume, d'où
  Podman ne laisse aucun lien sortir : un agent peut remplacer un dossier par un
  lien à tout moment.
- **Secrets** : une variable donnée par son nom seul prend sa valeur dans
  l'environnement de la commande, jamais dans sa ligne.
- **Limites** : le projet entier peut en avoir une. Chaque sous-conteneur aussi,
  si `Machine::limites` est vrai : avec Podman, il faut une session systemd pour
  le compte (`dbus-user-session`, et `loginctl enable-linger` sur un serveur).

## 5. Arrêter, copier, relancer

`projet::arreter` arrête les sous-conteneurs et note ceux qui tournaient ; au
prochain lancement, ceux qui sont gardés (`Vie::Garde`) repartent avec leur état.
Les éphémères disparaissent. La mémoire vive ne suit pas.

`projet::exporter` écrit le volume sur sa sortie, `projet::importer` le lit sur
son entrée : à la charge du connecteur de le porter. L'export est refusé tant que
le conteneur tourne, l'import si le volume a déjà un contenu. Le dossier du projet
voyage à part.

Si la machine s'éteint d'un coup, rien n'a été noté : les services gardés sont
là, arrêtés, et c'est au moteur de Binome de les relancer.

## 6. Modèles et devcontainer.json

Un modèle (`modele::Modele`) dit l'image, les variables, les ports, les volumes,
l'utilisateur et les commandes à lancer. Il s'écrit en JSON. Cinq sont livrés :
`base`, `node`, `python`, `rust` et `go`, sur les images que Microsoft tient à jour
pour les `devcontainer.json`.

`devcontainer::lire` en fait un d'un `devcontainer.json`, commentaires et virgules
finales compris. Le fichier vient du projet, donc peut-être d'un agent :

| Demande | Ce qu'en fait Binome |
| --- | --- |
| `image`, `build`, `dockerComposeFile` avec `service` | lue ; un chemin hors du projet est refusé |
| `containerEnv`, `remoteEnv`, `forwardPorts`, `appPort`, `remoteUser`, `containerUser`, `workspaceFolder`, `mounts` de type `volume`, les commandes `on…`, `update…` et `post…` | appliquée |
| `privileged`, `capAdd`, `securityOpt`, `runArgs`, `build.options` | laissée de côté : des droits |
| `initializeCommand` | laissée de côté : se lance hors du conteneur |
| `workspaceMount`, un montage de type `bind`, `${localEnv:…}` | laissée de côté : lit la machine |
| `features` et ce que Binome ne connaît pas | laissée de côté |

Tout ce qui est laissé de côté est rendu avec sa raison, pour être montré.

## 7. Dans Binome

Le réglage « Un conteneur par projet » (`projectContainer`, application et projet)
est éteint par défaut ; éteint, tout part de l'ordinateur comme avant. Allumé :

- Le conteneur s'ouvre au premier besoin et se ferme 30 secondes après le dernier
  sous-conteneur (`gestion::Maitres`). Supprimer le projet efface son volume.
- Agents, modèles nus, terminaux de projet, recettes, services Compose et
  fabrication du Rust y partent. Restent dehors : le filtre réseau, le coffre, Git,
  les serveurs de langage, la conversion des documents et une application ouverte
  sur le bureau du PC.
- Un seul point d'entrée : `Maitres::ouvrir` rend un `Bail`, et
  `Bail::lancer(&SousConteneur)` la commande à lancer, à flux standard. Tant qu'un
  bail existe, le conteneur reste ouvert. La place sur la machine
  (`places().prendre`) se prend avant, comme sans le réglage.
- Les images se fabriquent toujours sur la machine, puis sont copiées dans la
  réserve (`Bail::apporter`) la première fois qu'un projet s'en sert.
- Le Podman du conteneur télécharge et fabrique les images de Compose par une
  sortie à lui, ouverte à tout Internet. Aucun sous-conteneur ne la voit.
- Ajouter un dossier au projet ferme et rouvre son conteneur, dès qu'il ne sert
  plus.

## Limites

- Avec le réglage, un service Compose ne sort pas sur Internet ; son journal le dit.
- Une image est gardée deux fois, sur la machine et dans la réserve, et la réserve
  n'est jamais nettoyée. Elle s'efface à la main, Binome fermé : `podman volume rm`
  du volume `binome-maitre-reserve-…`.
- « Podman dans les conteneurs » (`nestedPodman`) et « Machines virtuelles
  rapides » (`kvm`) ne vont pas avec ce réglage : le lancement est refusé avec la
  raison.
- Les `features` ne sont pas installées ; une variable qui complète celle de
  l'image (`${containerEnv:PATH}:…`) est laissée de côté.
- Un fichier Compose cité est lu, pas lancé : il passera par la vérification de
  [services.md](services.md).
- Debian donne à l'image une liste de droits que Binome n'accorde pas : Podman y
  écrit un message « Capabilities requested by user or image », sans effet.
- Pas essayé : macOS, Windows, Docker Desktop, SELinux, une image SSH ou VPN, un
  gros projet, un processeur ARM.

## Tests

`cargo test -p binome-maitre`, et `cargo test -p binome-server --test chat maitre::`
pour Binome entier contre un faux moteur. L'essai avec un vrai moteur est ignoré d'office :

    BINOME_ESSAI_PODMAN=/usr/bin/podman BINOME_ESSAI_ALPINE=alpine.tar \
      cargo test -p binome-maitre --test reel -- --ignored --nocapture

`alpine.tar` vient de `podman save docker.io/library/alpine:3`. L'essai lance un
projet, vérifie les fichiers, les liens, les réseaux, les secrets, les limites, la
sortie filtrée et la réserve d'images, puis copie le projet vers un second moteur
(`BINOME_ESSAI_VERS`) et vérifie que tout y repart.

Essayé le 28 décembre 2026 : Podman 5.4 vers Podman 6.2, Podman 6.2 vers Docker
29.10, Docker 29.10 vers Podman 5.4, et Podman 5.4 sur des groupes de contrôle v1
vers Podman 6.2, sur des machines simulées sans IPv6 ni limites ; Podman 5.4 sur
une Debian 13 entière en machine virtuelle, avec les limites.

Binome entier s'essaie aussi : recette, serveur montré, agent (un faux harness),
services avec une image fabriquée, une partie du projet et un volume.

    BINOME_ESSAI_MOTEUR=podman=/usr/bin/podman \
      cargo test -p binome-server --test chat maitre::a_real -- --ignored --nocapture

Essayé le 28 décembre 2026 avec Podman 5.4, Podman 6.2 et Docker 29.10. Pas
essayé : un vrai harness avec un compte, et la fabrication du Rust.
