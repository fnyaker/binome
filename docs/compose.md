# Binome sur un serveur, avec Docker Compose

Binome dans un conteneur, pour une machine qui a déjà Docker. Podman sans administrateur tourne **dans** ce conteneur et y lance ceux des agents : Binome ne reçoit jamais la socket de Docker, qui vaut root sur la machine, et n'est pas « privileged ». Sur une machine consacrée à Binome, l'installation sans conteneur ([installation-serveur.md](installation-serveur.md)) reste mieux enfermée (§ 5).

## 1. Ce qu'il faut

- Linux avec les cgroups v2, et **Docker 29.7** ou plus récent, installé en administrateur, avec Compose. Plus vieux, il ne laisse pas un conteneur au réseau de la machine limiter les siens.
- Le port 7070 et le suivant libres. `BINOME_PORT`, dans `compose.yaml`, les change.
- 5 Go libres au moins, 20 conseillés.

## 2. Installer, mettre à jour

Mets [`compose.yaml`](../conteneurs/serveur/compose.yaml) et [`seccomp.json`](../conteneurs/serveur/seccomp.json) dans un même dossier, puis :

```sh
docker compose up -d
docker compose exec binome binome associer
```

La seconde commande donne l'accès à ton téléphone ou à ton ordinateur, avec les mêmes choix que `sudo binome serveur --associer` ([acces-distant.md](acces-distant.md)). Les harness s'installent ensuite depuis les Réglages.

Mettre à jour : `docker compose pull && docker compose up -d`. Rien ne revient seul à l'ancienne version si la nouvelle ne démarre pas : donne alors sa version à `image:`. Les données converties, elles, ne reviennent pas ([sauvegardes.md](sauvegardes.md)).

Pour construire l'image depuis le dépôt, enlève le `#` devant `build:`, puis `docker compose build`.

## 3. Le réseau

Le conteneur a le réseau de la machine (`network_mode: host`), pour garder les règles de Binome : il n'écoute que sur `127.0.0.1`, puis, si tu ouvres l'accès par certificat, sur une adresse **de réseau privé**, jamais une autre. **N'ajoute pas de `ports:`** : Docker ouvrirait le port sur toutes les adresses de la machine, sans passer par son pare-feu.

Tailscale ne marche pas encore ici : Binome ne voit pas celui de la machine. `docker compose exec binome binome adresse` donne l'adresse locale avec son jeton, pour un tunnel SSH.

## 4. Les données et la clé

| Volume | Contenu |
| --- | --- |
| `binome_donnees` | projets, sauvegardes, coffre chiffré, harness, images des agents |
| `binome_cle` | `coffre.cle`, la clé du coffre, et `jeton`, qui ouvre tout Binome |

Les deux sont créés au premier lancement et jamais remplacés. Si le coffre est là sans sa clé, Binome refuse de démarrer et le dit. Sauvegarde la clé, **ailleurs** que les données :

```sh
docker compose exec binome cat /etc/binome/coffre.cle
```

`docker compose down` garde les volumes ; `down -v` efface tout, clé comprise.

`docker compose logs` montre les démarrages et les pannes ; le détail est dans Réglages, « Diagnostic ». Pour lancer Podman avec le compte de Binome : `docker compose exec binome binome --compte podman ps`.

## 5. Sécurité

Le conteneur démarre en root pour préparer ses volumes, puis Binome et Podman tournent sous un compte sans aucun droit. Un conteneur d'agent garde les limites et les règles habituelles ([securite.md](securite.md)). Ce que `compose.yaml` relâche, et pourquoi :

| Réglage | Pourquoi | Ce que cela coûte |
| --- | --- | --- |
| `seccomp.json` | Docker interdit de créer un espace d'utilisateurs, dont Podman a besoin | le filtre de Podman, plus deux appels qui donnent un nom à un conteneur ; il refuse toujours ce qu'il ne cite pas |
| `apparmor=unconfined` | le profil de Docker interdit les montages | AppArmor ne retient plus le conteneur |
| `systempaths=unconfined` | sinon le noyau refuse à un conteneur d'agent un `/proc` à lui | tout `/proc` est visible du conteneur de Binome, pas de ceux des agents |
| `writable-cgroups=true` | pour limiter la mémoire et le processeur des agents | le conteneur règle ses propres groupes, pas ceux de la machine |
| `/dev/net/tun` | le réseau des images en construction | |

- **Un agent qui s'échapperait de son conteneur** aurait les droits du compte `binome`, donc tous les projets et le coffre ouvert, comme sans Compose. Il verrait aussi le réseau de la machine. Il lui faudrait encore une faille du noyau pour devenir root ; ce serait alors un root presque sans droits, mais le vrai root de la machine, pas celui d'un espace à part.
- Qui peut lancer Docker sur cette machine peut tout y lire, jeton et clé compris.
- **Sans limites.** Quand Docker ou le noyau ne permet pas de limiter, Binome refuse de démarrer. `BINOME_SANS_LIMITES: "oui"`, dans `environment:`, passe outre : un agent peut alors prendre toute la mémoire et tout le processeur, et créer des processus sans fin. Le reste ne change pas.

## 6. Limites

- « Podman dans les conteneurs » demande en plus `/dev/fuse`, que `compose.yaml` ne donne pas.
- Docker seulement : Podman refuse `writable-cgroups`. Avec Podman sur la machine, prends l'installation sans conteneur ([installation-serveur.md](installation-serveur.md)).
- Pas essayé : ARM, SELinux (Fedora), Docker sans root, Docker Desktop, un vrai harness avec un compte, « Un conteneur par projet ».

## 7. Moteur et tests

| Fichier de `conteneurs/serveur/` | Rôle |
| --- | --- |
| `Containerfile` | compile le programme sur Debian 12 (il tourne ensuite avec toute glibc 2.35 ou plus récente), puis fabrique l'image, sur Debian 13. `--target programme-seul --output <dossier>` ne sort que le programme |
| `demarrer.sh` | prépare les volumes, la clé et les limites, puis descend au compte `binome` |
| `commande.sh` | `binome` dans le conteneur : le vrai programme, avec le compte, le port et le jeton |

```sh
conteneurs/serveur/tests/lancer.sh            # un vrai Docker et un faux Binome
conteneurs/serveur/tests/lancer.sh <image>    # l'image entière
```

Essayé le 28 décembre 2026 avec Docker 29.10, dans des machines virtuelles : Debian 13 (noyau 6.12) avec le vrai programme (image fabriquée, recette lancée par Binome avec ses limites, association par certificat, arrêt propre, redémarrage de la machine, recréation), et Ubuntu 24.04 (noyau 6.8, AppArmor strict) avec un faux.
