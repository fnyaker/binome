# Installer Binome sur un serveur

Un serveur Linux toujours allumé, sans écran, fait tourner Binome jour et nuit :
il démarre avec la machine et se relance seul après une panne.

| Ta machine | Quoi faire |
| --- | --- |
| neuve, ou consacrée à Binome (une VM par exemple) | une commande, § 1 |
| elle a déjà Docker | [Docker Compose](compose.md) |

## 1. Installer, mettre à jour

```sh
curl -fsSL https://github.com/fnyaker/binome/releases/latest/download/setup.sh | sudo bash
sudo binome serveur --associer
```

La première commande télécharge le programme prêt à l'emploi, vérifie son
empreinte, installe les paquets qui manquent (Podman, Node.js…) et pose Binome en
service. La seconde l'ouvre à ton téléphone ou à ton ordinateur, **sur le réseau
local** (§ 4).

La première met aussi à jour. L'ancien programme reste dans
`/usr/local/lib/binome/` ; si le nouveau ne répond pas, l'ancien revient et
Binome repart avec lui. **Seul le programme revient, pas les données** : un
projet déjà converti par la version neuve ne s'ouvre plus qu'en lecture seule
avec l'ancienne ([sauvegardes.md](sauvegardes.md)). Copie `/var/lib/binome`
avant une grosse mise à jour.

| À la place de `sudo bash` | Effet |
| --- | --- |
| `bash -s -- --essai` | montre ce qui serait fait, sans rien changer |
| `sudo bash -s -- --version v0.1.0` | une version précise |

L'empreinte vient de la même page que le programme : elle écarte un
téléchargement abîmé, pas un dépôt GitHub volé.

## 2. Ce qu'il faut

- Un processeur x86 ou ARM, 64 bits.
- Linux avec **systemd 247** ou plus récent, les **cgroups v2** et une glibc 2.36 ou
  plus récente : Debian 13, Ubuntu 24.04, Fedora, Arch, openSUSE Tumbleweed et leurs suivants.
- 5 Go libres au moins, 20 conseillés.

Les paquets s'installent seuls (`installation/dependances.sh`). À la main :

| | Commande |
| --- | --- |
| Debian, Ubuntu | `sudo apt install podman uidmap passt dbus-user-session curl nodejs npm` |
| Fedora | `sudo dnf install podman shadow-utils passt curl nodejs-npm` |
| Arch | `sudo pacman -S podman shadow passt curl nodejs npm` |
| openSUSE | `sudo zypper install podman shadow passt curl nodejs-default npm-default` |

Podman 4 (Ubuntu 24.04) se sert de `slirp4netns` au lieu de `passt`, et le
Node.js de cette version est trop vieux pour certains harness : il faut 20.19, ou 22.12 et plus
récent. Les services Compose qui partagent **une partie** du projet demandent des
versions précises : voir [services.md](services.md) § 2.

`sudo binome serveur --verifier` regarde la machine sans rien changer. Chaque ligne
est « bon », « à savoir » (Binome marche, avec une limite) ou « bloquant », avec le
remède.

## 3. Ce qui est posé

`binome serveur` porte les scripts du dossier [`installation/`](../installation) ;
`--aide` dit ses options. Relancer l'installation ne refait que ce qui manque.

| Chemin | Contenu | Lisible par |
| --- | --- | --- |
| `/usr/local/bin/binome` | le programme | tous |
| `/etc/systemd/system/binome.service` | le service | tous |
| `/etc/binome/moteur.env` | le port et le jeton | root |
| `/etc/binome/coffre.cle` | la clé du coffre | root |
| `/var/lib/binome/projets` | les projets | le compte `binome` |
| `/var/lib/binome/coffre/secrets.json` | le coffre chiffré | le compte `binome` |
| `/var/lib/binome/Binome/sauvegardes` | les sauvegardes des projets | le compte `binome` |

Le compte `binome` n'a ni mot de passe, ni shell de connexion, ni `sudo`, et
n'est pas dans le groupe `docker`, qui vaut root. L'installation lui donne des
identifiants pour ses conteneurs (`/etc/subuid`, `/etc/subgid`) et une session
permanente (`loginctl enable-linger`) : sans elle, Podman sans root n'a ni
`/run/user/<numéro>` ni le droit de limiter la mémoire de ses conteneurs.

Garde les agents en conteneur (le défaut). « Sur le PC, sans conteneur » leur
donne tous les droits du compte `binome`, donc tous les projets et le coffre.

**Changer le service** : `sudo systemctl edit binome`, jamais le fichier posé, que
la mise à jour remplace. Par exemple, `/home` est caché à Binome ; pour confier
un de ses dossiers à un projet, écris `[Service]` puis `InaccessiblePaths=`, et
donne au compte `binome` le droit de lire ce dossier.

**Docker sans root** : le compte `binome` doit avoir le sien (voir
[la documentation de Docker](https://docs.docker.com/engine/security/rootless/)),
et `/etc/binome/moteur.env` la ligne
`DOCKER_HOST=unix:///run/user/<numéro>/docker.sock`. Pas encore essayé.

## 4. Joindre Binome

Le moteur n'écoute que sur le serveur lui-même (`127.0.0.1`), puis, une fois l'accès
ouvert, sur son adresse de réseau privé. **N'ouvre jamais ses ports à Internet**
(ni sur ta box, ni chez ton hébergeur), et ne mets pas de relais devant.

Sur le serveur :

```sh
sudo binome serveur --associer
```

La commande ouvre l'accès en HTTPS, puis montre une adresse, un code et un QR à
lire avec ton téléphone, ou à ouvrir sur ton ordinateur. Cet appareil est alors
**à toi** : il peut tout faire dans Binome, terminal compris, et associer les
suivants depuis Réglages, « Appareils ». Relance-la pour en associer un autre, ou
si tu n'en as plus aucun.

Elle s'ouvre par un certificat, sur l'adresse privée de la machine : **réseau local
seulement**, jamais une adresse publique. Si la machine n'en a pas (un serveur loué),
ou en a plusieurs sans que l'une serve à sortir, elle dit les choix, à donner par
`--mode tailscale|certificat` et `--nom <nom ou adresse>`.

**Un pare-feu sur le serveur** (Fedora Server, `ufw`) bloque ton téléphone tant que tu
n'y laisses pas entrer ton réseau. Par exemple, pour un réseau en 192.168.1 :

```sh
sudo ufw allow from 192.168.1.0/24 to any port 7070:7074 proto tcp
sudo firewall-cmd --permanent --add-rich-rule='rule family=ipv4 source address=192.168.1.0/24 port port=7070-7074 protocol=tcp accept' && sudo firewall-cmd --reload
```

Pour joindre Binome du dehors, Tailscale est possible. Permets-le d'abord au compte :

```sh
sudo tailscale up
sudo tailscale set --operator=binome
sudo binome serveur --associer --mode tailscale
```

L'accès se rouvre seul au redémarrage de la machine. Le détail, et ce que peut
chaque appareil : [acces-distant.md](acces-distant.md).

### En secours : un tunnel SSH

Sans Tailscale ni réseau commun, depuis un ordinateur, par SSH, avec les deux ports (l'interface et les cartes) et
les mêmes numéros des deux côtés :

```sh
ssh -L 7070:127.0.0.1:7070 -L 7071:127.0.0.1:7071 toi@serveur
```

Puis, sur le serveur, demande l'adresse et ouvre-la dans le navigateur de
l'ordinateur :

```sh
sudo binome serveur --adresse
```

Si l'ordinateur a déjà un Binome sur ces ports, change celui du serveur
(`BINOME_PORT` dans `/etc/binome/moteur.env`, les cartes prennent le suivant),
puis `sudo systemctl restart binome`.

Par ce tunnel, le navigateur compte comme la machine elle-même : c'est de là, et
seulement de là, que l'accès des appareils se ferme ou se règle à l'écran.

**Le jeton** ouvre tout Binome. Il est créé à l'installation et ne change pas au
redémarrage. Il ne va ni dans le journal du système, ni dans l'environnement de ce
que Binome lance. Ne le colle ni dans un message ni dans un
script. Pour en changer, efface `/etc/binome/moteur.env` et relance
l'installation avec le même programme, puis `sudo systemctl restart binome`.

## 5. La clé du coffre, et quoi sauvegarder

Le coffre garde les secrets chiffrés. Sa clé, 32 octets au hasard en
hexadécimal, est créée une seule fois ; elle n'est jamais affichée ni remplacée.
systemd la remet au moteur dans un fichier privé
(`$CREDENTIALS_DIRECTORY/coffre-cle`), et elle reste à root sur le disque.

**Clé perdue, coffre illisible** : aucun secours, chaque secret serait à redonner.
Sauvegarde :

1. `/var/lib/binome` (projets, sauvegardes, coffre), sur un autre disque ou une
   autre machine ;
2. `/etc/binome/coffre.cle`, **ailleurs** : un gestionnaire de mots de passe par
   exemple. Qui a les deux lit tous les secrets.

Si le coffre est là sans sa clé, l'installation refuse d'en créer une neuve et le
dit. La clé n'est pas chiffrée par `systemd-creds` : elle serait liée à cette
machine, et sa sauvegarde ne se relirait pas ailleurs. Chiffre plutôt le disque.

Le détail du fichier est dans [coffre-serveur.md](coffre-serveur.md).

## 6. Regarder, arrêter, retirer

```sh
systemctl status binome
sudo journalctl -u binome -n 50      # démarrages et pannes
sudo systemctl restart binome
```

Le détail est dans le journal technique, jeton masqué : Réglages, « Diagnostic »,
ou `/var/lib/binome/projets/.journal/` ([entretien.md](entretien.md) § 3).

Après cinq pannes en cinq minutes, systemd renonce. Corrige la cause, puis
`sudo systemctl reset-failed binome && sudo systemctl start binome`. À l'arrêt
comme après une panne, les conteneurs des agents sont retirés ; leurs volumes et
les fichiers des projets restent.

Pour lancer Podman à la main avec ce compte, il lui faut sa session :

```sh
n=$(id -u binome); cd /
sudo -u binome env HOME=/var/lib/binome XDG_RUNTIME_DIR=/run/user/$n \
  DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$n/bus podman ps
```

```sh
sudo binome serveur --retirer                            # garde projets, coffre, clé et compte
sudo binome serveur --retirer --effacer-donnees-et-cle   # efface tout, sans retour
```

`--essai` montre d'abord ce qui serait fait. Une réinstallation reprend les
données et la clé gardées.

## 7. Construire le programme

Pour un autre état du dépôt que les versions publiées, avec Docker :

```sh
docker build -f conteneurs/serveur/Containerfile --target programme-seul --output sortie .
sudo sortie/binome serveur --paquets
```

Sans Docker : Rust 1.89, Node.js, cmake, un compilateur C++ et libclang, puis
`cd web && npm ci && npm run build`, et `cargo build --release -p binome`. Ce
programme-là ne tourne pas sur une distribution plus ancienne que celle où il est
construit ; l'installation l'essaie avant de toucher à quoi que ce soit.

## 8. Publier une version

Mets la version dans `Cargo.toml`, puis pousse l'étiquette du même nom (`v0.1.0`).
`.github/workflows/publier.yml` construit les programmes x86 et ARM, les lance sur
Debian 12, Ubuntu 24.04 et Fedora, pousse l'image `ghcr.io/fnyaker/binome`, puis publie
le tout d'un coup : `binome-linux-x86_64`, `binome-linux-aarch64`, `SHA256SUMS`,
`setup.sh`, `compose.yaml` et `seccomp.json`. Une version publiée ne se remplace pas.
À la première, rends l'image publique dans les réglages du paquet, sur GitHub.

Une PR qui touche à ce fichier ou au `Containerfile` du serveur fait la même chose à
blanc : tout se construit et se lance, rien n'est publié.

## 9. Tests

```sh
installation/tests/lancer.sh            # tout ; un mot en plus choisit les essais
```

Sans dépendance et sans root : chaque essai a une fausse racine et de fausses
commandes système. `shellcheck` passe en plus s'il est installé.

Essayé pour de vrai, dans des machines virtuelles, le 28 décembre 2026 :

| | systemd | Podman |
| --- | --- | --- |
| Debian 13 | 257 | 5.4.2 |
| Ubuntu 24.04 | 255 | 4.9.3 |
| Fedora 45, SELinux actif | 262 | 6.1.3 |

Sur les trois : installation, démarrage, retrait complet, et, depuis le contexte
du service, une image fabriquée puis un conteneur sans root dont les limites de
mémoire et de processeur s'appliquent. Sur Debian et Fedora aussi : moteur tué
puis relancé, redémarrage de la machine, mise à jour ratée puis retour, port
déjà pris, réinstallation avec la même clé. Les options de durcissement écartées
sont dites, avec la raison, dans `installation/binome.service`.

Le 29 décembre 2026, `setup.sh` entier, servi par un dépôt local et lancé sur les images
« cloud » d'origine de Debian 13, Ubuntu 26.04, Fedora 45 et Arch : paquets, service,
ouverture sur l'adresse privée, puis, avec la commande des Réglages, la même machine
reliée comme PC. Sur Fedora aussi : redémarrage, mise à jour, retrait. Sur Arch, une image
vieille de deux semaines oblige à mettre tout le système à jour et à redémarrer ; le
script le fait et le dit. Ubuntu 24.04 (Podman 4.9)
marche comme serveur, mais son Podman est refusé pour un PC relié : la commande dit quoi
faire et n'installe rien. Sur openSUSE Tumbleweed, seuls les paquets ont été essayés.

Pas encore essayé : ARM, une version vraiment publiée, un pare-feu, Docker sans root, Tailscale sur un serveur, un vrai
harness dans son conteneur sous ce service.
