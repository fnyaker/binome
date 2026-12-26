# Carte Fichier (chantier 8)

Tout fichier du projet s'ouvre dans une carte « Fichier », qui choisit comment
le montrer, suit ses changements en direct, garde ses versions et se laisse
annoter. Modèle `fichier`, manifeste `{ "fichier": true }`, paramètre `chemin`
(sorte `fichier`) : l'interface la dessine elle-même, comme la carte Code, dont
elle reprend le moteur ([code.md](code.md)).

## 1. Montrer

| Type | Affichage | Ce que l'humain y fait |
| --- | --- | --- |
| Markdown | rendu, source, ou les deux côte à côte | modifie la source (Ctrl+S) |
| PDF | page par page, défilement continu, zoom, texte à sélectionner, recherche | annote une zone, remplit un formulaire et l'enregistre |
| HTML | la page, isolée sur l'origine des cartes, sans réseau ; ou sa source | la modifie |
| Image, SVG | ajustée, 100 %, zoom, déplacement | annote une zone |
| CSV, TSV | la table (500 premières lignes, puis la suite), triable, filtrable | « Modifier dans un Tableau » |
| XLSX, XLSM, XLS, ODS | feuilles en onglets, valeurs, triables | lit |
| DOCX, PPTX, ODT, ODP, RTF, DOC, PPT | converti en PDF | annote |
| Audio, vidéo | lecteur | repère un instant |
| Mermaid (`.mmd`) | rendu et source | modifie la source |
| Code, texte | l'éditeur de la carte Code | modifie |
| 3D, DXF, KiCad | « Ouvrir dans Vue 3D » (Vue 2D, Électronique) : le modèle fait déjà ce travail | |
| Autre | nom, taille, « Télécharger » | |

- Sans fichier choisi, la carte montre les fichiers récents du projet et une recherche.
  Fichier absent : elle le dit, attend qu'il apparaisse, et propose d'en choisir un autre.
- Dans un document, un lien vers un fichier du projet l'ouvre dans sa carte ; `a.rs:12` et `a.rs#L3-L9` y montrent les lignes.
- Un fichier réécrit se recharge sans perdre la page, le zoom ni la position ; une
  modification non enregistrée n'est jamais écrasée (même règle que la carte Code).
- Un fichier déposé dans le canevas sans modèle à lui se pose en carte Fichier.
  Dans la carte Code, « Ouvrir en carte » en pose une.
- Elle écoute `projet/fichier` seulement si le fichier demandé est le sien : elle va alors à
  la `page` ou à la `ligne`. Pour un autre fichier que le texte, `montrer_fichier` (§ 4) s'en charge.

- Un formulaire PDF pas enregistré reste dans le navigateur (comme un brouillon) et se repose sur le
  PDF s'il a changé entre-temps. Les scripts d'un PDF et ses formulaires XFA ne sont jamais lancés.

## 2. Versions

Les versions de la carte Code couvrent tous les fichiers. Le menu « Versions » liste celles
du fichier (auteur, heure) ; en choisir une la montre à la place du disque, avec un bandeau
« Version de 14:32, par Assistant » et « Revenir à cette version », « Comparer », « Fermer ».

**Comparer** avec le disque : différence de lignes pour un texte ; pour une image ou une page de
PDF, côte à côte, superposées avec un curseur, ou différences en couleur ; « Page changée » va à la
prochaine page de PDF qui diffère.

Un binaire de plus de 5 Mio n'a pas de contenu gardé : la version se liste, dite « sans contenu ».

## 3. Annoter

L'humain trace un rectangle (page de PDF, image), choisit des lignes ou un instant, écrit un
mot. L'annotation se voit sur le fichier et dans une liste ; elle se modifie, se résout,
se rouvre, s'efface (annulable). « Envoyer à… » la donne à un agent, avec l'extrait : le texte de la
zone et son image découpée. Sans envoi, elle reste là, et les agents la lisent avec `annotations`.

« Citer dans le fil » joint au message une pastille `rapport.pdf p.3` (ou `film.mp4 1:24`),
avec l'image découpée.

Rangement : une clé d'état de la carte, `annotation:<id>` :

```ts
type Annotation = {
  chemin: string; auteur: string; quand: string; texte: string;
  ou: { page?: number; zone?: [number, number, number, number]; lignes?: [number, number]; instant?: number };
  extrait: string; // le texte de la zone ou des lignes, 2 000 caractères au plus
  etat: "ouverte" | "resolue";
  reponses: { auteur: string; quand: string; texte: string }[];
};
```

`zone` : x, y, largeur, hauteur, de 0 à 1. Une annotation posée sur une page que le fichier n'a
plus reste dans la liste, marquée « ancienne version ».

## 4. Outils des agents

- `montrer_fichier { chemin, page?, ligne?, instant? }` : ouvre le fichier chez l'humain, dans
  sa carte Fichier si elle existe, sinon dans une nouvelle, posée à une place libre. Un agent ne
  montre que ce qu'il voit ; la réponse dit si l'humain n'a pas le projet ouvert.
- `annotations { chemin?, toutes? }` : celles qui sont ouvertes (`toutes` : aussi les résolues),
  avec leur id, leur place, leur extrait et leurs réponses.
  Cinquante par lecture ; un agent n'y voit pas celles d'un dossier supplémentaire qu'il ne voit pas.
- `repondre_annotation { id, message?, resoudre? }` : `message` (4 000 caractères au plus) ou `resoudre`
  (`true` ferme, `false` rouvre), ou les deux. Une carte copiée porte les mêmes ids : la réponse va
  dans chaque copie.
- Pour garder un fichier sous les yeux sur un canevas : `creer_carte { modele: "fichier", parametres: { chemin } }`.

## 5. Convertir

Un document de bureau se convertit en PDF par LibreOffice **dans un conteneur**, sans réseau, le
fichier seul monté en lecture : image « documents » (`binome-documents:<empreinte>` : LibreOffice,
polices, poppler), construite à la première demande, après un geste de l'humain (« Préparer
l'affichage des documents », environ 1 Go). Le résultat est gardé par empreinte du
contenu dans `<projet>/conversions/` (200 Mo au plus, les plus vieux partent ; hors des sauvegardes).
Conteneurs éteints : `soffice` du PC s'il existe, avec un profil à part et les macros
coupées ; sinon la carte dit quoi faire. Une conversion : 2 minutes au plus, une à la fois par projet.

Le conteneur n'a ni réseau, ni privilège, ni dossier où écrire : le PDF sort par sa sortie
standard. Il sert dès qu'un seul agent du projet est en conteneur (comme Git, [code.md](code.md) § 4) ;
sans moteur de conteneurs, c'est une erreur, jamais un repli sur le PC. Partout, LibreOffice n'exécute
aucune macro et ne va pas chercher ce qu'un document cite ailleurs ; sur le PC, rien d'autre ne lui
ferme le réseau. Un document fait 50 Mio au plus, son PDF 100.

Les classeurs se lisent dans le moteur (crate `calamine`), sans conteneur : 5 000 lignes et 200
colonnes par feuille au plus, et la carte dit ce qui manque.

## 6. API

Sous `/api/projects/{id}/code` pour le contenu (mêmes règles de chemin et d'erreur que [code.md](code.md) § 5).
`version` et `cote` (`avant` ou `apres`, défaut `apres`) lisent une version au lieu du disque.

```ts
type Vue = "markdown" | "pdf" | "html" | "image" | "table" | "classeur" | "document" | "audio" | "video" | "mermaid" | "texte" | "modele" | "autre";
type Infos = {
  chemin: string; existe: boolean; vue: Vue; modele: string | null; // "vue-3d"…, si vue vaut "modele"
  taille: number; empreinte: string; type: string; ecriture: boolean; modifie: string;
};
```

| Route | Rôle |
| --- | --- |
| `GET infos?chemin=&version=&cote=` | `Infos` (un fichier absent : `existe: false`, 200) |
| `GET octets?chemin=&version=&cote=` | les octets, avec `Range`, `ETag` (l'empreinte), `nosniff`, une politique `sandbox` ; `telecharger=1` : en pièce jointe ; `?token=` pour `<video>` |
| `PUT octets?chemin=&base=&nom=` | le corps remplace le fichier si `base` est encore son empreinte (409 sinon) ; 50 Mio au plus ; une version de l'humain |
| `GET page-html?chemin=&version=&cote=` | `{ adresse }` : la page sur l'origine des cartes, avec les fichiers voisins qu'elle demande (dossier de la page et dessous), CSP sans réseau, billet comme une carte |
| `GET classeur?chemin=&feuille=&version=&cote=` | `{ feuilles: string[], feuille: string, lignes: string[][], tronque: boolean }` |
| `GET document?chemin=&version=&cote=` | `{ etat: "pret" \| "a-preparer" \| "preparation" \| "conversion" \| "erreur", raison: string \| null }` ; lance la conversion si l'image est là |
| `POST document/preparer?chemin=&version=&cote=` | l'humain insiste : construit l'image si elle manque, ou retente ce qui a échoué ; même réponse |
| `GET document/pdf?chemin=&version=&cote=` | le PDF, avec `Range` |
| `GET recents` | `{ chemin, quand }[]` : 30 au plus, les derniers changés |

Ce que l'interface doit savoir de ces routes :

- `ecriture` vaut `false` pour une version, un projet archivé et un dossier en lecture seule. Un texte
  de plus de 1 Mio, ou qui n'en est pas un, a la vue `autre`.
- Une version dont le contenu n'a pas été gardé répond **410**, avec la raison en texte ; une version ou
  un côté qui n'a pas ce fichier, 404 (`existe: false` dans `infos` pour un côté vide).
- `PUT octets` rend `{ empreinte }`, la base de l'enregistrement suivant. `base` vide : le fichier ne
  doit pas exister encore. Le 409 est un texte simple, sans différence ; 413 au-delà de 50 Mio.
- `page-html` : l'adresse est `/h/<billet>/<nom>` ; les voisins viennent du disque, même pour une
  ancienne version de la page. 400 si le fichier n'est pas du HTML, 503 sans origine des cartes.
- `classeur` : les nombres ont un point décimal, les dates s'écrivent `2026-12-25 14:30`, les booléens
  `VRAI` et `FAUX` ; une formule montre sa dernière valeur ; les feuilles masquées sont listées. 404 pour
  une feuille inconnue, 400 pour un fichier illisible ou protégé, 413 pour un classeur trop gros
  (50 Mio, ou trop une fois décompressé).

`montrer_fichier` envoie `{ type: "montrerFichier", carte, chemin, page?, ligne?, instant? }` : les clients
qui regardent ce projet vont à la carte (un avis seulement, si l'humain est en train d'écrire).
L'avancement d'une préparation ou d'une conversion s'annonce : `{ type: "document", chemin, etat, raison }`,
pour chaque `chemin` qui a été demandé et attend. L'image prête, ces documents se convertissent sans autre
demande : `preparation`, `conversion`, puis `pret` ou `erreur`. Un échec reste jusqu'à `document/preparer`
(« Réessayer ») ou un autre contenu. Pour une version, le message ne dit que le chemin : redemander `document`.
Les trois routes répondent 400 pour un autre fichier qu'un document, 413 au-delà de 50 Mio ;
`document/pdf`, 404 tant que ce n'est pas prêt.

## 7. Pas dans cette livraison

Modifier un classeur ou un document de bureau dans la carte ; indexer le texte des PDF (chantier 14).
