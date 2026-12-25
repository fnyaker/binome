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

## Image et reconstruction

Chaque harness a une image, construite par Binome à partir d'un `Containerfile`
généré : Node 22 (Debian bookworm), git, curl, Python 3, uv, ripgrep, jq, procps,
les paquets npm du harness (`npm install -g …`), le pont MCP
`/usr/local/bin/binome-mcp` et le relais réseau `/usr/local/bin/binome-relais`
(`crates/binome-agents/src/binome-relais.js`). Elle s'appelle `binome-<harness>:<empreinte>` : 12
chiffres de l'empreinte (FNV-1a) du `Containerfile`. Quand la recette change,
l'empreinte change et l'image se reconstruit toute seule ; sinon elle est
réutilisée (`image inspect`). La première fois prend quelques minutes (délai : 15
minutes) ; l'agent est alors « en démarrage » avec le détail « Préparation du
conteneur de … ». Deux agents du même harness qui démarrent ensemble ne
construisent l'image qu'une fois.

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
harness.

## Ce qui reste à faire

- En réseau filtré, un harness qui ignore `HTTPS_PROXY` ne sort pas du tout ;
  Git par SSH non plus.

- Les harness sans recette (Copilot, Cursor, goose, Kimi, Kilo, Devin, Grok) ne
  savent pas encore tourner en conteneur : l'agent échoue avec un message qui
  renvoie au choix « Sur le PC ».
- La configuration copiée peut être volumineuse (historique de `.claude`) ; aucun
  filtre n'est appliqué.
