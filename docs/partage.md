# Exporter, importer, partager

Un fichier reçu n'est jamais sûr : Binome le relit en entier, refait tout à
neuf, et dit ce qu'il a laissé de côté.

## 1. Un projet entier

**Exporter** : Réglages du projet, « Export et modèle ». Le fichier `.binome`
est un zip :

| Entrée | Contenu |
| --- | --- |
| `binome.json` | genre, `version`, nom, date, accent, agents (nom, harness, modèle, effort, rôle, consigne), rôles |
| `projet.json` | le document : canevas, cartes, documents, flux, mémoire, modèles, vues |
| `conversation.json`, `images/` | les 20 000 derniers messages, si la case est cochée (elle ne l'est pas) |
| `fichiers/` | les fichiers du projet, si la case est cochée |
| `pieces/` | les documents que les cartes se passent et que le projet cite encore ([back-end.md](back-end.md) § 5) |
| `plugins/<nom>/` | les plugins dont il se sert, sauf ceux qu'on décoche ou que leur licence retient ([plugins.md](plugins.md) § 4) ; `version` vaut alors 2 |

N'y sont jamais : les valeurs des secrets (remplacées par `[secret NOM]`
partout, et un fichier qui en contient une n'est pas emporté), les accords, le
journal d'audit, l'historique du document, les conversations importées
([historique.md](historique.md)), les dossiers partagés, un dossier de
travail à toi, les serveurs MCP, les réglages de sécurité, `.git`, les liens,
`node_modules` et les autres exclus des sauvegardes, et les noms qui servent aux
secrets (`.env`, `*.pem`, `id_rsa`…). Si le trousseau ne répond pas, rien ne
sort. Binome ne reconnaît que les secrets de son coffre et ces noms : un mot de
passe écrit ailleurs dans un fichier part avec lui.

**Importer** : à l'accueil, « Importer un projet… ». C'est toujours un nouveau
projet. Avant d'y travailler :

- les cartes redemandent l'accès au réseau, même si tes réglages l'ouvrent à toutes ;
- les flux sont éteints et à valider ;
- les agents ont les droits par défaut ; leurs consignes sont à relire ; un
  harness inconnu ici passe par celui par défaut ;
- les fichiers qui, où qu'ils soient, peuvent faire lancer des commandes (`.binome`, `.claude`,
  `.mcp.json`…) sont nommés.

Refusés en entier : chemin qui sort du dossier, lien, doublon, plus de 2 Gio
reçus, 3 Gio décompressés, 512 Mio par fichier, 50 000 entrées ou cent fois la
taille du fichier (au-delà de 200 Mio), version plus récente que ce Binome. Un
refus ne laisse rien sur le disque.

Depuis un appareil associé, importer demande le droit « Peut changer les
réglages ».

## 2. Des cartes, des flux, des rôles

Un fichier `.binome.json`, lisible : `{ "binome": "partage", "version": 1,
"modeles": […], "roles": […] }` ; un modèle a la forme de `docs/modeles.md`.

| Quoi | Le donner | Le recevoir |
| --- | --- | --- |
| Une carte du canevas | ses réglages, « Partager » | « Modèles », « Ouvrir un fichier partagé… » |
| Un modèle gardé | « Modèles », le bouton Partager | idem |
| Un flux | ses actions, « Partager dans un fichier » | « Nouveau flux », « Ouvrir un fichier partagé… » |
| Un rôle | Réglages, « Rôles » | Réglages, « Rôles » |

On voit le contenu, les sites que chaque carte demandera, et ce qu'on a déjà,
avant de garder. Rien ne s'écrase : à l'identique, c'est sauté ; un nom pris en
reçoit un autre (« Météo 2 »). Une carte part sans son contenu ni ses accords ;
un canevas emporte les cartes faites maison dont il se sert.

## 3. Le format

`version` augmente quand un ancien Binome lirait mal un nouveau fichier. Un
fichier plus récent est refusé avec un message ; un plus ancien se convertit à
la lecture (`crates/binome-server/src/echange`). Un champ facultatif ajouté ne
change pas la version.
