# Serveurs MCP ajoutés par l'humain

En plus des outils de Binome, l'humain donne aux agents d'autres serveurs MCP :
un logiciel de CAO, une base de données, un service en ligne. Binome les
décrit au harness à l'ouverture de la session (`mcpServers` de `session/new`) ;
c'est le harness qui les lance ou les joint, et qui demande l'autorisation
d'utiliser leurs outils.

Un service en ligne qui a sa page de connexion (Google, Notion…) se relie sans
clé : [services-relies.md](services-relies.md).

## Modèle

| Champ | Rôle |
| --- | --- |
| `name` | nom unique (casse ignorée) : lettres sans accent, chiffres, `-` et `_`, 32 caractères au plus ; `binome` est pris |
| `kind` | `command` (défaut de l'interface), `http` (Streamable HTTP) ou `sse` (ancien protocole) |
| `command`, `args`, `env` | pour `command` : le programme, ses arguments, ses variables `{ name, value }` |
| `url`, `headers` | pour `http` et `sse` : l'adresse, ses en-têtes `{ name, value }` |
| `ports` | ports du PC que le serveur doit joindre (voir « Réseau ») |
| `everyone` | donné d'office à chaque agent sans sélection ; **`false` par défaut** |

Une commande n'est pas lue par un shell : l'interface la découpe en mots
(guillemets compris) sans interpréter `$` ni `|`. Pour un script, écrire
`sh -c '…'`.

| Niveau | Où | Effet |
| --- | --- | --- |
| Application | `mcpServers` de `reglages.json` (Réglages, « Serveurs MCP ») | proposés à tous les projets |
| Projet | `mcpServers` de `project.json` (Réglages du projet) | s'ajoutent ; un serveur du projet **remplace** celui de l'application du même nom |
| Agent | `mcp` : liste de noms | seulement ceux-là ; absent, ceux donnés d'office |

Dans l'interface, un serveur ajouté à un projet est donné d'office à ses
agents ; un serveur ajouté aux réglages attend d'être coché. L'agent jetable
d'un flux, fait d'après un agent, reprend son choix. « Coller une configuration »
lit la forme que donnent les pages des serveurs MCP
(`{ "mcpServers": { "nom": { "command": …, "args": … } } }`).

Un changement (serveur, sélection, valeur d'un secret) relance la session de
l'agent à son prochain message.

Un plugin allumé dans le projet donne aussi les siens ([plugins.md](plugins.md)
§ 8) : seulement aux agents dans un conteneur, et derrière ceux de l'humain quand
deux portent le même nom.

## Secrets

`${secret:NOM}`, dans un argument, une variable, une adresse (pas dans son nom
d'hôte) ou un en-tête, est remplacé au lancement par la valeur du secret du
projet ou de l'application (coffre, [securite.md](securite.md)). Les réglages
ne gardent que le nom. La référence est écrite par l'humain : elle marche même
si le secret n'est pas donné à l'agent en variable d'environnement. Le harness
connaît alors la valeur (il lance le serveur avec), et un agent qui peut lire
les processus de son conteneur aussi ; elle reste masquée dans le fil et les
journaux.

Un secret sans valeur : l'agent travaille sans ce serveur, et le fil le dit.

## Essayer un serveur

« Essayer la connexion » (pendant la saisie) ou « Essayer » (sur la ligne) lance
ou joint le serveur depuis le PC, demande ses outils, les montre, puis l'arrête.
Un échec dit pourquoi : programme absent, secret sans valeur, adresse
injoignable, réponse qui n'est pas du MCP. L'essai dure 60 secondes au plus
(`uvx` ou `npx` téléchargent parfois au premier lancement) et s'arrête d'un
geste. `POST /api/serveurs-mcp/essai`, `{ serveur, projet? }`, rend
`{ outils: [{ nom, description }] }` ; les secrets sont masqués dans les erreurs,
une redirection vers un autre site n'est pas suivie, et un appareil distant n'y a
pas droit : l'essai lance une commande sur le PC.

## Où tourne le serveur, et son réseau

| Agent | `command` | `http`, `sse` |
| --- | --- | --- |
| dans un conteneur | dans ce conteneur : le programme doit être dans l'image ou s'installer (`npx`, `uvx`…) | joint depuis le conteneur |
| sur le PC | sur le PC, avec les droits de l'humain | joint depuis le PC |

Dans un conteneur au réseau filtré (défaut) :

- l'hôte d'une adresse distante est autorisé pour les agents qui reçoivent le
  serveur, et pour lui seul (journal d'audit : « autorisé (serveur MCP) ») ;
  la liste noire l'emporte ;
- le port d'une adresse locale (`localhost`, `127.0.0.1`) et les `ports`
  déclarés sont relayés vers le PC. L'agent peut donc joindre ces ports du PC,
  et aucun autre ;
- un serveur lancé par commande qui sort sur Internet passe par le proxy, comme
  l'agent : ses domaines se cochent ou s'autorisent depuis le fil. Un
  programme qui ignore `HTTPS_PROXY` ne sort pas.

Le harness annonce s'il sait joindre une adresse (`mcpCapabilities`). Sinon le
serveur n'est pas donné, et le fil le dit.

## Exemple : un logiciel de CAO

FreeCAD ouvert sur le PC, avec son extension MCP qui écoute sur le port 9875 :

| Champ | Valeur |
| --- | --- |
| Nom | `freecad` |
| Commande | `uvx freecad-mcp` |
| Ports du PC | `9875` |

L'agent pilote FreeCAD, exporte la pièce dans son dossier de travail, et
l'affiche dans une carte liée au fichier ([cartes.md](cartes.md)). `uvx`
télécharge le serveur au premier lancement : cocher la liste « PyPI » du réseau.

## Limites

- L'essai se fait depuis le PC. Un agent dans un conteneur lance son propre
  serveur, avec les programmes de l'image et son réseau filtré : un essai réussi
  ne garantit pas qu'il y démarre.
- Un serveur ajouté est du code tiers : ses réponses entrent dans le contexte
  de l'agent. N'ajouter que ceux en qui on a confiance.
