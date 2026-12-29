# Partage des fichiers entre fils

Chaque fil autre que le principal travaille dans son propre dossier
(`<projet>/fils/<id du fil>/`). À chaque tour, son travail entre dans le projet,
et il reçoit celui des autres. C'est Git qui réunit, dans un dépôt propre à
Binome (crate `binome-partage`, côté serveur `chat/partage.rs`). Le fil
principal travaille directement dans le projet.

## Dans l'application

### Qui a un dossier

Le réglage `workspace` de l'agent doit valoir `shared` (le défaut). Avec `copy`,
l'agent a sa copie ([copies.md](copies.md)). Avec `project`, il reste dans le
dossier du projet. Un agent dont le rôle est en lecture seule aussi : il n'a rien
à isoler. Le dossier est préparé au lancement de la session du fil.

### Quand il se partage

- **Avant un tour**, le travail des autres arrive dans le dossier. L'agent
  l'apprend au début de son tour, avec la liste des fichiers. Ce partage est
  sauté tant qu'un autre membre du même fil travaille.
- **Après un tour** réussi, avant que la réponse parte aux autres agents. Le
  travail entre en une version au nom de l'agent. Un tour arrêté ou en erreur ne
  partage rien à sa fin.
- **Avec l'outil `partager`** (sans argument), tout de suite : quand un autre a
  besoin de ce qui est fini, ou pour reprendre ce qu'il vient de faire. L'outil
  répond ce qui est entré et ce qui est arrivé, ou ce qu'il faut régler.
- **Avant les outils qui voient le projet** : `commiter`, `pousser`,
  `recuperer`, `demander_avis`, `tester_version`, `diagnostics`, `deployer` et
  `montrer_fichier`. Si le partage échoue ou rencontre un conflit, l'outil n'est
  pas lancé et l'agent reçoit la raison.

Les recettes d'un fil (voir [apercu.md](apercu.md)) tournent dans son dossier,
sous le nom « recette · nom du fil ». La recherche dans les connaissances porte
sur le projet : elle dit à l'agent que le travail de son fil depuis son dernier
partage n'y est pas.

### En cas de conflit

À la fin d'un tour, l'agent est renvoyé **une fois** au travail avec la liste des
fichiers à régler. Si le conflit reste, un message dans le fil le dit : « Le
travail de « … » n'est pas encore entré dans le projet ». La réponse qui part aux
autres agents le précise aussi. Une fois le conflit réglé, le travail entre au
partage suivant.

### Ranger et rouvrir un fil

Ranger un fil ([fils.md](fils.md)) enregistre l'état de son dossier dans le dépôt
puis efface le dossier. Un travail pas encore entré dans le projet n'y entre pas
pour autant : il reste dans le dépôt. Un fil rouvert retrouve son dossier tel
qu'il était.

### Sans dossier

Si Git manque, si le projet est trop gros ou si le dossier ne peut pas se faire,
le fil travaille directement dans le projet. Un message le dit une fois dans le
fil, avec la raison.

### Ce qui manque dans le dossier d'un fil

- Ce que `.gitignore` écarte : dépendances installées, `.env`, fichiers
  fabriqués. L'agent les réinstalle.
- L'historique Git du projet : `.git` n'est pas copié.
- Les fichiers trop gros, secrets ou impossibles à partager (§ 2). L'agent est
  prévenu quand un de ses fichiers reste dans le dossier du fil.

Un agent qui travaille sur un autre PC (voir
[conteneurs-distants.md](conteneurs-distants.md)) n'a pas de dossier par fil : il
travaille là-bas dans un miroir du projet.

## 1. Ce que fait un partage

1. **Relever le projet.** L'humain et ses programmes y écrivent aussi.
2. **Photographier le dossier du fil.**
3. **Réunir.** Deux changements à des endroits différents d'un même fichier se
   mélangent.
4. **Poser le résultat** dans le projet, puis dans le dossier du fil.

- **Conflit.** Changé des deux côtés au même endroit : rien n'entre dans le
  projet. Le second à partager reçoit les deux versions entre des marques, les
  règle et partage de nouveau. Un fichier où il reste des marques n'entre pas.
  Un fichier impossible à mélanger (une image, un fichier effacé d'un côté)
  garde la version du fil, qui est prévenu.
- **Rien n'est écrasé.** Avant d'écrire, chaque fichier est comparé à ce que le
  dépôt en sait. S'il a changé entre-temps, rien n'est écrit et l'opération
  recommence, trois fois au plus.

## 2. Ce qui ne part pas

| Motif | Exemple |
| --- | --- |
| Ignoré | `.gitignore`, `node_modules`, `target` |
| Trop gros | plus de 50 Mio (réglable) ; 2 Gio pour tout le dossier |
| Secret | `.env`, `*.pem`, ou un fichier qui contient une valeur du coffre |
| Lien | un lien qui sort du dossier |
| Nom, illisible, spécial | un nom avec `\`, un fichier sans droit de lecture, un tube |

La liste est rendue à chaque sauvegarde, pour la montrer avant d'éteindre une
machine. Un fichier déjà partagé qui entre dans un de ces cas garde sa dernière
version partagée : il ne passe jamais pour effacé. Les dossiers vides ne
partent pas non plus.

## 3. Changer de machine

- `sauver` garde l'état d'un fil, même au milieu d'un tour, et rend son id.
- `connus` dit ce que l'autre machine a déjà ; `envoyer` écrit dans un flux
  d'octets seulement ce qui manque. Le connecteur transporte ce flux : ni
  adresse, ni SSH.
- `recevoir` vérifie tout, puis rend l'id de l'état arrivé. Le même des deux
  côtés : tout est là. Un flux coupé ou abîmé ne change rien.
- `refaire` recrée le dossier et le fil continue. `reunir` se fait là où est le
  projet, `avancer` là où est le dossier.
- **Machine arrêtée de force.** Son état arrive plus tard, à part
  (`Arrivee::Reste`). `restes` liste ce que le fil n'a pas, en disant ce qu'il a
  aussi changé depuis ; `recuperer` le mélange à son dossier, avec des marques
  s'il le faut, et `oublier_restes` l'abandonne.

## 4. Sécurité

- Git ne tourne jamais dans un dossier où un agent écrit : ni sa configuration,
  ni ses crochets, ni ses filtres ne sont lus. Binome lit et écrit lui-même les
  fichiers, sans suivre de lien.
- Le dépôt est hors de portée des agents, et sans rapport avec celui de
  l'utilisateur, dont le `.git` n'est jamais touché.
- Ce qui arrive d'une autre machine est vérifié : objets complets, taille
  bornée, chemins sûrs, liens qui restent dans le dossier.

## 5. Mesures

Sur le code de Binome (28 décembre 2026, 4 cœurs, `cargo run --release -p
binome-partage --example mesurer -- <dossier>`) : ouvrir un fil 1 s, le sauver
sans changement 0,08 s, partager un fichier 0,4 s, refaire son dossier sur une
autre machine 0,2 s. L'état entier pèse 4 Mo ; ensuite, un petit fichier changé
part en 475 octets.

## 6. Limites connues

- L'opération est bloquante et une seule passe à la fois par projet.
- Dépendances installées et fichiers fabriqués ne suivent pas : un fil neuf les
  refait.
- Lire et écrire sans suivre de lien existe aussi dans `binome-server`
  (`code/disque.rs`) : à réunir quand la fin du plan sera dans `main`.
- Le passage d'un état d'un dépôt à l'autre (§ 3) est essayé sur une même
  machine, pas encore entre deux vraies.
- Il faut Git 2.38 ou plus.
