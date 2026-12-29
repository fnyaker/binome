# Un worker : une machine de plus, sans personne devant

Un worker est une machine Linux à part (un petit serveur, un vieux PC) où ce Binome fait travailler des agents. C'est un PC relié ([connecteur.md](connecteur.md)), avec trois différences : une seule commande l'installe, il démarre avec la machine et se relance seul, et il accepte tous les projets d'office. Il exécute les mêmes conteneurs, avec les mêmes refus et les mêmes limites ([conteneurs-distants.md](conteneurs-distants.md)).

## En ajouter un

1. Ouvrir l'accès à Binome ([acces-distant.md](acces-distant.md)). Par Tailscale, la machine doit être sur le même réseau Tailscale.
2. Dans Réglages, « Machines », « Ajouter un worker » donne une commande, bonne une fois et quinze minutes.
3. La coller sur la machine, avec un compte qui a `sudo`.

La commande télécharge le programme `binome` de ce serveur, vérifie son empreinte, puis lance `binome worker`. Celui-ci vérifie la machine, crée un compte `binome` sans droits, inscrit le worker et pose le service `binome-worker`. Une machine qui ne convient pas est refusée avant tout changement, avec le remède.

**Ce qu'il faut** : Linux avec systemd 247 ou plus récent, les cgroups v2 et **Podman 5** ou plus récent (Debian 13, Ubuntu 25.04, Fedora, Arch ; pas Ubuntu 24.04) ou un Docker 26 sans root. Les paquets sont ceux d'un serveur ([installation-serveur.md](installation-serveur.md) § 1), sans Node.js. Il faut aussi le même processeur que ce Binome, et une distribution qui n'est pas plus ancienne que celle où il a été construit. Binome doit lui-même tourner sous Linux. Une machine est un serveur Binome ou un worker, jamais les deux.

| À ajouter à la fin de la commande | Effet |
| --- | --- |
| `--nom ferme` | le nom à montrer ; par défaut, celui de la machine |
| `--coeurs 4 --memoire 8192` | ce qu'il offre au plus ; par défaut, tout |
| `--projets a,b` | les seuls projets qu'il accepte ; par défaut, tous |

`sudo ./binome-worker worker --essai '…'` montre ce qui serait fait, sans rien changer.

## Vivre avec

| | |
| --- | --- |
| le mettre à jour | après une mise à jour du serveur, coller une commande neuve : le worker garde sa place, son nom et ses choix. `--coeurs`, `--memoire` et `--projets` les changent |
| éteindre ou redémarrer la machine | rien à faire : le service rend d'abord le travail au serveur ([eteindre.md](eteindre.md)), 90 s au plus |
| le laisser au repos | « J'éteins ce worker », dans Réglages, « Machines » ; « Le remettre au travail » l'annule |
| voir ce qu'il fait | `systemctl status binome-worker`, `sudo journalctl -u binome-worker -n 50` |
| le retirer | dans Réglages, « Machines », puis sur la machine : `sudo binome worker --retirer`. Avec `--effacer-donnees-et-cle`, le compte et ses copies de projets partent aussi |

Un programme neuf qui ne démarre pas laisse revenir l'ancien. Une inscription refusée ne change rien : le worker reprend avec son ancien serveur.

## Sécurité

- **Un worker reçoit les fichiers des projets qu'il accepte** et le jeton court du harness. N'en fais un que d'une machine à toi.
- L'adresse du programme porte un secret, qui dure autant que l'invitation. `curl` n'y vérifie pas le certificat, qui peut être fait maison : c'est l'empreinte SHA-256, dans la commande copiée depuis Binome, qui dit si le programme est le bon.
- Le service tourne sous le compte `binome`, sans shell, sans `sudo`, hors du groupe `docker`, avec le durcissement du serveur. Il n'ouvre aucun port.
- Retiré du serveur, le worker s'arrête et ne se relance pas (code de fin 78).

## Limites

- Aucune mise à jour automatique : un worker qui n'a plus la version du serveur refuse les images, et l'agent le dit.
- Une image inutile reste sur son disque jusqu'à `podman image prune`, à lancer avec ce compte.
- Les limites d'un PC relié valent ici : seul Claude Code y travaille, ni recettes ni services.
- **Essayé** le 28 décembre 2026 dans des machines virtuelles, avec la commande copiée d'un vrai serveur : installation, programme tué puis relancé, redémarrage de la machine, arrêt propre, mise à jour, retrait du serveur, puis de la machine. Sous Debian 13 (Podman 5.4), un vrai conteneur s'est lancé, relié à ses sockets et arrêté avec les droits de ce service.
- **Pas essayé** : deux machines distinctes, Tailscale, Fedora, Arch, Docker sans root, un autre processeur, un vrai harness avec un compte.

## Moteur

| Pièce | Rôle |
| --- | --- |
| `binome-server/src/machines/programme.rs` | `GET /api/machines/programme/{secret}` : le programme qui tourne ici |
| `POST /api/machines/code` `{ "worker": true }` | l'invitation et la commande entière |
| `binome/src/worker.rs` | `binome worker` : les scripts d'`installation/`, portés par le programme |
| `installation/installer.sh --worker`, `binome-worker.service` | l'installation et le service |
| `binome connecter --worker` | s'inscrit et rend la main |

Tests : `installation/tests/lancer.sh worker`, `crates/binome/tests/connecter.rs`, `web/e2e/machines.spec.ts`.
