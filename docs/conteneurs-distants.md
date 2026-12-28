# Un conteneur sur une machine reliée

Un PC relié au serveur ([connecteur.md](connecteur.md)) peut faire tourner les conteneurs d'un projet. La crate `binome-distant` les lance, comme s'ils tournaient au serveur. Au serveur, elle rend une **commande ordinaire**, dont l'entrée, la sortie et le code de fin sont ceux du conteneur. Ce qui lance déjà des conteneurs n'a donc rien à apprendre.

**Aucun agent ne part encore tout seul sur un PC.** Les machines ne sont pas dans les places ([machines.md](machines.md)), et les fichiers du projet n'y vont pas encore : le conteneur y trouve un dossier vide, gardé d'une fois à l'autre.

## Choisir ce que le PC accepte

Tout se règle sur le PC, et se vérifie sur le PC. Par défaut, il ne lance rien.

    binome connecter --projets tous --coeurs 4 --memoire 8192

| Réglage | Effet |
| --- | --- |
| `--projets tous`, `aucun`, ou des identifiants séparés par des virgules | les projets dont il lance les conteneurs. L'identifiant est le nom du dossier du projet, dans le dossier des projets du serveur |
| `--coeurs`, `--memoire` | le total pour tous les conteneurs à la fois |

Le PC demande un moteur sans administrateur : Podman 5 ou plus, ou Docker 26 ou plus en mode « rootless ».

| Refusé par le PC | Pourquoi |
| --- | --- |
| un conteneur sans limite de cœurs et de mémoire | il pourrait tout prendre |
| ce qui dépasse l'offre, avec ceux qui tournent déjà | le serveur a ses propres places, le PC ne lui fait pas confiance |
| une offre réduite, avec un moteur qui ne sait pas limiter ([conteneur-de-projet.md](conteneur-de-projet.md)) | la limite ne serait pas tenue |
| un service, un groupe, un conteneur détaché | pas encore fait |
| un dossier qui n'est pas sur ce PC, les sockets d'un autre conteneur | |

## Ce qui se passe

1. `Comptoir::chez(machine, lien, projet)` rend un `Distant`. Le lâcher arrête tout ce qu'il a lancé.
2. `Distant::apporter(image)` envoie le `Containerfile`. Le PC fabrique l'image si elle lui manque, puis la met dans la réserve de ses projets. Si le nom obtenu n'est pas celui que le serveur attend, les deux Binome n'ont pas la même version : c'est un refus.
3. `Distant::lancer(sous, sockets)` rend deux commandes, comme `Bail::lancer` : celle qui lance et suit (`binome conteneur-distant <socket> <secrets…>`) et celle qui retire (`… --arreter <socket>`). La première ne sert qu'une fois.
4. Sur le PC, `Atelier::servir` ouvre le conteneur du projet, à part de ceux d'un Binome qui tournerait aussi là (`distant-<projet>`), et y lance le sous-conteneur.

**Le conteneur ne survit pas à son lien.** La commande tuée, le serveur arrêté, le réseau coupé plus de 45 secondes, le permis retiré ou `binome connecter` terminé : le PC le retire.

## Les flux

| Genre | Ouvert par | Détails | Contenu |
| --- | --- | --- | --- |
| `conteneur` | le serveur | `projet` | la demande, puis l'entrée ; en retour les étapes, la sortie, les erreurs et le code |
| `socket` | le PC | `projet`, `conteneur`, `socket` | une connexion, octet pour octet |

Une trame fait un octet de genre, quatre de longueur, puis le contenu (1 Mio au plus). Le serveur n'envoie jamais plus de 256 Kio d'entrée que le programme n'a pas encore avalée ; le PC le vérifie. Il lit donc toujours la suite, et apprend un arrêt même quand le programme ne lit plus rien.

## Ce qui reste au serveur

- **Le filtre réseau et le coffre.** Le conteneur n'a pas de réseau : il trouve dans `/run/binome` les sockets citées par sa demande, et chaque connexion remonte au serveur. Celui-ci vérifie la machine, le projet, le conteneur et le nom de la socket. Un conteneur fini n'a plus droit à rien. Au plus 64 connexions à la fois par conteneur ; les suivantes attendent.
- **Les secrets non demandés.** Le PC ne reçoit que ceux que la demande nomme, avec leur valeur. Ils ne passent par aucune ligne de commande ni aucun journal.

Le nom d'un secret vient du serveur, et le moteur du PC tourne hors de tout conteneur : un secret nommé `DOCKER_HOST` ou `LD_PRELOAD` y changerait tout. Le PC les lui passe donc sous des noms à lui (`BINOME_SECRET_…`) ; ils ne retrouvent le leur que dans le conteneur du projet.

## Brancher la suite

- **Les fichiers du projet** : `Dossiers::preparer(lien, projet)` rend, avant chaque lancement, le dossier du projet sur le PC et les dossiers confiés en plus (le foyer du harness, par exemple). `DossiersVides` est là en attendant.
- **Les places** : `AppState::projet_distant(machine, projet)` donne le `Distant` d'une machine reliée. `Accueil::suivre` prévient des arrivées et des départs.

## Limites

- Une image se fabrique avec le réseau du PC, sans le filtre, comme au serveur : accepter un projet, c'est accepter les étapes de fabrication de son image.
- Pas encore : un terminal, un second programme dans le même conteneur, un aperçu (le serveur qui joint une application du conteneur), les services.
- Au plus 200 connexions à la fois par PC, tous conteneurs confondus.
- Essayé entre deux bouts d'un même programme, avec un vrai Podman 6.2 sans administrateur : fabriquer l'image, lancer, relayer, joindre une socket, arrêter. **Pas essayé** : deux vraies machines, macOS, un vrai harness, les limites réelles de cœurs et de mémoire.

## Tests

`cargo test -p binome-distant`. Avec un vrai moteur :

    BINOME_ESSAI_MOTEUR=podman=/usr/bin/podman \
      cargo test -p binome-distant --test ensemble -- --ignored --nocapture
