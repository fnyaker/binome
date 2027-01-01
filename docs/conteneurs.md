# Les agents dans des conteneurs

## Pourquoi

Un agent qui travaille sur un projet lance des commandes, installe des outils,
écrit des fichiers. Sur le PC, il aurait les droits de l'humain sur tout son
dossier personnel. Dans un conteneur, il est root **chez lui** : il peut tout
installer, et les seuls dossiers du PC qu'il voit sont le dossier de travail de
son projet et les dossiers que l'humain lui confie (voir
[dossiers.md](dossiers.md)).

## Ce qui est monté

| Sur le PC | Dans le conteneur | Rôle |
| --- | --- | --- |
| le dossier de travail du projet : `<racine des projets>/<projet>/espace-agents/` par défaut, ou celui choisi par l'humain | `/projet` (dossier de travail) | le travail de l'agent, visible par l'humain |
| `<racine des projets>/.conteneurs/<harness>/home/` | `/root` | la copie de la configuration du harness |
| chaque dossier supplémentaire visible de l'agent | `/dossiers/<nom>`, `:ro` sauf s'il est en écriture (`z` en plus avec Podman sous SELinux) | les dossiers que l'humain partage (voir [dossiers.md](dossiers.md)) |

Rien d'autre. Ce que l'agent écrit ailleurs que dans `/projet` et les dossiers
en écriture disparaît avec le conteneur (`--rm`), à la fin de la session.

Au réglage « Un conteneur par projet », ces conteneurs partent dans celui du
projet, avec les mêmes montages : voir
[conteneur-de-projet.md](conteneur-de-projet.md).

## Étiquette et limites

Chaque conteneur porte l'étiquette `--label fr.binome.projet=<id du projet>` :
l'arrêt d'urgence retrouve ainsi tous les conteneurs de Binome, même ceux d'une
exécution précédente. Il est lancé avec `--cpus` (la moitié des cœurs par
défaut) et `--memory` (4096 Mo par défaut), réglables à trois niveaux, ou sans
limite. Voir [securite.md](securite.md).

## Réseau : filtré par défaut

Par défaut (liste blanche ou liste noire), le conteneur est lancé avec
`--network none` et ne sort que par le proxy du moteur, joint par des sockets
unix montées sur `/run/binome` ; le script `binome-relais` de l'image rouvre
sur `127.0.0.1` le proxy (`HTTPS_PROXY=http://127.0.0.1:3128`), le moteur
(pont MCP) et les modèles locaux, puis lance le harness. Le mode « illimité »
garde `--network host` : le conteneur partage alors le réseau du PC, y compris
ses services locaux. Tout est décrit dans [securite.md](securite.md) (§ 6).

## Configuration copiée

Les comptes, réglages et modèles du harness (par exemple `~/.config/opencode` et
`~/.local/share/opencode`) sont copiés du PC vers
`<racine>/.conteneurs/<harness>/home/`, avant chaque lancement. La copie ne va
que dans un sens :

- seuls les fichiers absents de la copie, ou **plus récents sur le PC**, sont
  copiés ; un fichier que le conteneur a mis à jour (un jeton renouvelé) n'est
  pas écrasé tant que le PC n'a pas de version plus récente ;
- le PC n'est jamais modifié, et sa configuration n'est jamais montée ;
- les liens symboliques sont ignorés, des deux côtés (un lien posé par l'agent
  dans la copie ne redirige pas les écritures de Binome) ;
- les chemins absents sont ignorés.

Les chemins copiés sont donnés par la recette de chaque harness
(`ContainerRecipe::config`, `crates/binome-agents/src/catalog.rs`).

## Connexion de Claude Code

Claude Code garde sa connexion dans `~/.claude/.credentials.json` : un jeton
d'accès de quelques heures et un jeton de renouvellement qui **ne sert qu'une
fois**. Avec deux copies, celle qui renouvelle périme l'autre : Claude Code
finit par « OAuth session expired and could not be refreshed », et vide sa
copie, qui devient plus récente que celle du PC. Ce fichier ne suit donc pas la
règle ci-dessus (`ContainerRecipe::login`, `crates/binome-agents/src/connexion.rs`) :

- le conteneur ne reçoit **jamais** le jeton de renouvellement, seulement le
  jeton d'accès ; un agent ne peut donc ni déconnecter le PC, ni garder l'accès
  au compte au-delà de ce jeton ;
- moins de cinq minutes avant la fin, Binome lance `claude auth status` sur le
  PC : c'est Claude Code qui renouvelle sa propre connexion, avec ses verrous.
  Un essai raté est refait une minute plus tard ;
- pendant toute la session, Binome regarde chaque seconde la connexion du PC et
  remplace celle du conteneur si elle diffère. Claude Code relit ce fichier :
  la session continue sans être relancée.

Si la connexion est vraiment perdue, l'agent passe à « connexion requise » et le
fil dit de lancer `claude auth login` sur le PC.

## Connexion d'Antigravity

`agy` range son compte dans le trousseau du système, ou, sans trousseau joignable
(serveur, conteneur) et par SSH, dans
`~/.gemini/antigravity-cli/antigravity-oauth-token`. Le conteneur ne reçoit que ce
fichier : la connexion ouverte par Binome le fait donc écrire (elle passe
`SSH_CONNECTION`), et `agy` le lit aussi sur le PC quand le trousseau est vide. Un
compte déjà dans le trousseau ne suit pas : se connecter une fois depuis Binome.

Ce fichier suit la règle ordinaire, sans `login` : le jeton de renouvellement de
Google sert plusieurs fois (la réponse à un renouvellement n'en donne pas d'autre),
donc deux copies ne se périment pas. L'agent, root dans son conteneur, peut en
revanche le lire, comme ceux de Codex et de Gemini CLI.

Le reste de `~/.gemini` ne suit pas en entier : seulement les réglages, les
compétences et `GEMINI.md`, ni les conversations, ni les journaux, ni le compte de
Gemini CLI.

## Image et reconstruction

Chaque harness a une image, construite par Binome à partir d'un `Containerfile`
généré : Node 22 (Debian bookworm), git, curl, Python 3, uv, ripgrep, jq, procps,
les paquets npm du harness à leur version épinglée ([entretien.md](entretien.md) § 2), le pont MCP
`/usr/local/bin/binome-mcp` et le relais réseau `/usr/local/bin/binome-relais`
(`crates/binome-agents/src/binome-relais.js`). Elle s'appelle `binome-<harness>:<empreinte>` : 12
chiffres de l'empreinte (FNV-1a) du `Containerfile`. Quand la recette change,
l'empreinte change et l'image se reconstruit toute seule ; sinon elle est
réutilisée (`image inspect`). La première fois prend quelques minutes (délai : 15
minutes) ; l'agent est alors « en démarrage » avec le détail « Préparation du
conteneur de … ». Deux agents du même harness qui démarrent ensemble ne
construisent l'image qu'une fois.

Antigravity n'est pas sur npm : son image prend l'archive officielle du registre
ACP (`ContainerRecipe::archive`, `catalog.rs`), avec une adresse et une somme SHA-256
par processeur (amd64, arm64). Si la somme diffère, la construction échoue. Il se
mettrait à jour tout seul : `AGY_CLI_DISABLE_AUTO_UPDATE=true` l'en empêche. L'image
pèse environ 1,1 Go.

Le pont MCP est un script Node sans dépendance
(`crates/binome-agents/src/binome-mcp.js`) : le binaire `binome` du PC ne peut pas
être monté dans l'image (autre glibc). Il fait ce que fait `binome mcp` sur le PC.

À la fin de la session, Binome lance `<moteur> rm -f <conteneur>` : Docker ne
retire pas le conteneur quand on tue son client.

## Réglage

Réglages, rubrique « Sécurité et conteneurs », « Conteneurs » (`containers` dans `reglages.json`) :

| Valeur | Choix |
| --- | --- |
| `auto` (défaut) | Podman s'il est installé, sinon Docker ; erreur claire si aucun |
| `podman` / `docker` | ce moteur-là, ou une erreur claire s'il manque |
| `off` | « Sur le PC, sans conteneur » : le harness est lancé directement, comme avant |

Les moteurs détectés sont dans `GET /api/harnesses` (`containerRuntimes`),
cherchés dans les mêmes dossiers que les harness. Un changement du réglage
relance la session de l'agent à son prochain message. Le réglage existe aussi
pour un projet et pour un agent, qui remplacent celui de l'application (voir
[securite.md](securite.md)).

## Podman et Docker

Podman sans root (le cas courant) fait écrire l'agent dans le dossier du projet
avec l'identifiant de l'humain : les fichiers lui appartiennent. **Docker en
root** (le démon tourne en root) crée au contraire des fichiers **appartenant à
root** dans le dossier du projet et dans la copie de configuration : l'humain
devra passer par `sudo` pour les supprimer. Préférer Podman, ou un Docker sans
root.

## Recettes

Les recettes du projet (`tester`, `montrer`…, voir [apercu.md](apercu.md))
tournent dans leur propre image, `binome-recettes:<empreinte>`, avec Node,
Python, Git et les outils demandés par `.binome/recettes.json`. Leur `/root` est
le dossier `<projets>/.conteneurs/caches/<projet>`, sans aucune configuration de
harness. Le terminal de l'humain s'ouvre dans la même image ([terminal.md](terminal.md)).

Les scripts de la carte Image ont aussi la leur, `binome-images:<empreinte>`, sans
réseau ni dossier du projet (voir [images.md](images.md) § 3).

## Podman dans les conteneurs

« Podman dans les conteneurs » (`nestedPodman`, application ou projet, coupé par
défaut) ajoute Podman à l'image des agents et des recettes, pour qu'ils
fabriquent et lancent eux-mêmes des conteneurs. Il tourne sous un compte sans
droits, sans `--privileged` ni socket du PC : seul l'appareil `/dev/fuse` est
donné en plus. Limites :

- il demande Podman comme moteur : avec Docker, le lancement est refusé, avec la
  raison ;
- les conteneurs du dedans partagent le réseau de celui qui les lance : filtré,
  il passe par le proxy ;
- ce qu'ils gardent disparaît avec le conteneur ;
- il n'a pas encore été essayé avec un vrai Podman.

Pour une base ou une API, préférer les services du projet, que Binome vérifie et
montre (voir [services.md](services.md)).

## Machines virtuelles

« Machines virtuelles rapides » (`kvm`, application ou projet, coupé par défaut)
donne `/dev/kvm` aux conteneurs des agents et des recettes : QEMU y tourne presque
à la vitesse de la machine, au lieu de tout simuler.

- C'est un appareil du noyau : un conteneur qui le reçoit peut essayer une faille de
  KVM. Rien d'autre n'est ajouté (ni `--privileged`, ni droit). L'allumer dans les
  réglages du projet qui en a besoin plutôt que partout ; un agent ne peut pas
  l'allumer, ni le recevoir seul.
- Il faut la virtualisation activée dans le BIOS, et que ton compte puisse ouvrir
  `/dev/kvm` : sinon le lancement est refusé, avec la raison. Avec Podman sans
  administrateur, le groupe `kvm` ne suit pas dans le conteneur : si le message de
  QEMU dit « Permission denied », `sudo setfacl -m u:$USER:rw /dev/kvm` donne
  l'accès à ton compte lui-même, jusqu'au redémarrage.
- Refusé avec « Barrière renforcée » et « Un conteneur par projet ». Un agent de ce
  projet reste sur le serveur ([conteneurs-distants.md](conteneurs-distants.md)).
- Pas encore essayé avec une vraie machine virtuelle.

## Git

Quand le projet ou un de ses agents tourne en conteneur, Git tourne lui aussi
dans l'image des recettes, sans réseau (`--network none`), et jamais sur le PC
dans le dossier du projet : un agent peut écrire dans `.git` de quoi lancer un
programme. Sans moteur de conteneurs, Git répond par une erreur ; il ne se
rabat pas sur le PC. Les serveurs de langage suivent la même règle, le projet en lecture seule. Voir [code.md](code.md) § 4 et § 6.

## Ce qui reste à faire

- En réseau filtré, un harness qui ignore `HTTPS_PROXY` ne sort pas du tout ;
  Git par SSH non plus.

- Les harness sans recette (Copilot, Cursor, goose, Kimi, Kilo, Devin, Grok) ne
  savent pas encore tourner en conteneur : l'agent échoue avec un message qui
  renvoie au choix « Sur le PC ».
- Codex garde aussi un jeton de renouvellement, encore copié tel quel ; sa
  connexion n'a pas été étudiée.
- Sur macOS, Claude Code garde sa connexion dans le trousseau : elle n'arrive
  pas dans le conteneur.
- La configuration copiée peut être volumineuse (historique de `.claude`) ; aucun
  filtre n'est appliqué.
