# Les services d'un projet

Une base de données, une API, un site : quand un projet a un fichier Compose,
Binome le vérifie, lance ses services dans des conteneurs et montre l'un d'eux
dans la carte Aperçu. Il faut Podman (avec `podman compose`) ou Docker (avec
Compose) sur le PC, même si les agents du projet travaillent sans conteneur.

## 1. La recette

```json
"services": { "compose": "compose.yaml", "service": "web", "port": 8080 },
"donnees": { "commande": "node remplir.js" }
```

| Clé | Sens | Défaut |
| --- | --- | --- |
| `compose` | le fichier, dans le dossier de travail ; remplace `commande` | obligatoire |
| `service` | celui que montre l'aperçu | le premier qui publie un port autre que celui d'une base |
| `port` | son port, dans le conteneur | le premier qu'il publie |

Un projet qui a `compose.yaml`, `compose.yml` ou `docker-compose.yml` et pas de
recette en reçoit une. `donnees` est la recette qui remplit les données d'essai.

## 2. Ce que Binome vérifie

Le moteur de conteneurs ne lit jamais le fichier du projet : Binome écrit le
sien, hors du projet, avec ce qu'il a compris. Une clé inconnue est refusée.

| Refusé | Pourquoi |
| --- | --- |
| `privileged`, `cap_add`, `security_opt`, `devices`, `pid`, `ipc`… | des droits sur le PC |
| `network_mode: host`, `host-gateway`, un réseau ou un volume `external` | le réseau du PC, ou celui d'un autre |
| un dossier hors du projet, même par un lien | un fichier du PC |
| la socket de Podman ou de Docker | elle vaut un accès complet au PC |
| un caractère de contrôle, même écrit `\u0001` | Binome s'en sert pour marquer la place d'un secret |
| `extends`, `include`, `secrets`, `configs` | un autre fichier, que Binome ne vérifie pas |

Toutes les raisons sont dites d'un coup, à l'humain comme à l'agent. `restart`,
`deploy`, `container_name` et d'autres réglages sans danger sont laissés de
côté, et c'est dit. Une variable vient du fichier `.env` du projet ou du coffre,
jamais du PC ; un secret ne peut pas entrer dans une image.

- **Dossiers du projet** : un agent peut changer un dossier en lien à tout moment,
  même après la vérification. Le moteur de conteneurs ne reçoit donc aucun
  chemin du projet, sauf celui du projet entier. Une partie (`./src:/src`) se
  monte par un sous-chemin du volume `<services>-projet-…`, d'où le moteur ne
  laisse aucun lien sortir. Il faut Docker 26 ; Podman 6 avec docker-compose, ou
  Podman 5.4 avec podman-compose 1.6. Plus vieux, Binome refuse et propose de
  partager le projet entier (`.:/app`, avec `working_dir`).
- **Images** : elles se fabriquent d'une copie privée du dossier (`context`),
  sans `.git` ni caches marqués (`CACHEDIR.TAG`), 5 Go au plus. Elle s'efface à
  l'arrêt des services.
- **Environnement** : Compose ne reçoit que ce qu'il lui faut pour joindre le
  moteur de conteneurs (`PATH`, `HOME`, `DOCKER_*`, proxy…) et les secrets du
  projet, pas le reste de l'environnement de Binome.
- **Accord** : quand un agent le demande, l'humain voit les services, leurs
  images et les ports, puis accepte. Un fichier inchangé dont les services
  tournent déjà ne se redemande pas, même si un Dockerfile a changé.
- **Réseau** : les services se parlent, mais ne sortent pas sur Internet, sauf
  avec le réseau « illimité ». Leurs images, elles, se téléchargent et se
  fabriquent avec le réseau du PC : c'est aussi ce que l'humain accepte.
- **Ports** : ceux que le fichier publie s'ouvrent sur `127.0.0.1` seulement ;
  les autres recettes les joignent à la même adresse. Un port déjà pris est
  signalé, et l'aperçu marche quand même.

## 3. Dans la carte Aperçu

« Services » montre chaque service, son état, son adresse et son journal.
« Arrêter » les arrête et garde leurs données. « Effacer les données d'essai »
demande une confirmation, puis efface les volumes nommés de ces services, les
relance et lance `donnees`. Sans services, « Remettre à zéro » lance `donnees`
seule. Les services ne se relancent pas seuls quand un fichier change : ils
partent du projet, pas de la copie de travail d'un agent.

## 4. Les agents

| Outil | Rôle |
| --- | --- |
| `deployer` | lance les services **sur ce PC** et rend leur état et leurs adresses, après accord |
| `remettre_donnees` | remet les données d'essai à zéro, après accord |
| `lire_journal` | avec `service`, le journal de l'un d'eux |
| `arreter_recette` | les arrête |

Publier **hors du PC** est autre chose : c'est la recette `deployer`, qui demande
toujours l'accord « Push Git » et ne part jamais d'un flux.

## 5. Dans un flux

Un script de langage `image` fabrique les images des services, `services` les
lance et rend leurs adresses, et une validation avec `apercu` demande l'avis de
l'humain devant l'application (voir [flux.md](flux.md) § 1). L'accord se donne
une fois par exécution. Le flux livré « Déployer puis demander l'avis » les met
bout à bout.

## 6. API

| Route | Rôle |
| --- | --- |
| `GET /api/projects/{id}/recettes/{nom}/services` | ce qui serait lancé (`detail`) ou le refus (`refus`), et l'état de chaque service |
| `GET …/recettes/{nom}/services/{service}/journal` | son journal, en texte |
| `POST …/recettes/{nom}/donnees` | remet les données à zéro ; répond à la fin |

## Limites

- Essayé à la main avec un vrai Docker 29 (fabrication, montages, remise à zéro).
  Avec un vrai Podman, seulement le refus d'un moteur trop vieux (4.9).
- Le volume qui mène au projet reste après l'arrêt, vide de données : l'effacer ne
  touche pas aux fichiers.
- Un volume sans nom n'est pas effacé avec les données d'essai.
- Un port UDP ou une plage de ports est refusé.
- 30 services au plus.

## Tests

`cargo test -p binome-core compose`, `cargo test -p binome-server --test chat
graphique` et `flux::services`, `web/e2e/graphique.spec.ts`.
