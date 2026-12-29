# Modèles de cartes et de canevas

Un modèle est une carte prête à l'emploi, réglable sans code. Une carte posée
d'après un modèle en est une **copie** : l'agent ou l'humain l'adapte sans
toucher au modèle. Un modèle se donne en fichier ([partage.md](partage.md)) et
s'écrit aussi sans agent ([sdk-cartes.md](sdk-cartes.md)).

## 1. Quatre niveaux

| Niveau | Où | Qui l'écrit |
| --- | --- | --- |
| livré | dans Binome (`crates/binome-core/livres/<id>/`) | personne |
| d'un plugin | dans un plugin allumé dans le projet, `plugin:id` ([plugins.md](plugins.md)) | personne |
| commun à tous les projets | `<projets>/.modeles/<id>.json` | l'humain |
| du projet | dans son document (`modeles`), donc sauvegardé et partagé avec lui | l'humain, un agent |

Un modèle est une carte, un canevas, ou un flux de travail. Les flux ont leur
propre place à l'écran, « Nouveau flux » dans la carte Flux ([flux.md](flux.md) § 2) ;
un flux et une carte d'un même niveau ne portent pas le même nom.

Pour un même id, le modèle du projet passe avant le commun, celui d'un plugin, puis le livré.
Livrés : **Kanban**, **Tableau**, **Graphique**, **Diagramme**, **Vue 2D**, **Vue 3D**,
**Électronique**, **Idées**, **Quiz et révisions**, **Prédictions**, **Débat**, **Recherche** ([recherche.md](recherche.md)), **Croquis**, **Flux** ([flux.md](flux.md)), **Aperçu**, **Navigateur**, **Qualité** ([qualite.md](qualite.md)), et le canevas **Appareil électronique**.

## 2. Ce que contient un modèle

`id`, `nom`, `version`, `description`, `aide` (le mode d'emploi pour un agent),
`largeur`, `hauteur`, `html`, `css`, `js`, `rust`, `backend`, `parametres` et `manifeste`.

Un paramètre : `nom`, `libelle`, `sorte`, `defaut`, `aide`, et `choix`,
`champs` ou `motif` selon la sorte :

| Sorte | Valeur |
| --- | --- |
| `texte`, `nombre`, `case`, `choix` | un texte, un nombre, vrai ou faux, une valeur de `choix` |
| `fichier` | un chemin ou un motif de fichier du projet ; avec `motif` (`**/*.{csv,tsv}`), les réglages proposent les fichiers qui le suivent |
| `sujet` | un sujet du bus |
| `agent` | le nom d'un agent ; vide : celui qui a créé la carte |
| `role` | le nom d'un rôle des réglages ; vide : tous les agents |
| `liste` | des lignes, chacune avec les `champs` et un `id` stable donné par le moteur ; un champ avec `si` (`regle=file`) ne se montre que si l'autre a cette valeur |

Les modèles livrés suivent la langue de Binome ; leur code est le même dans
toutes ([langues.md](langues.md) § 5).

Le moteur vérifie les valeurs (`binome_core::modeles`). Dans le manifeste,
`{{parametre}}` prend la valeur : régler un fichier ou un sujet donne à la carte
ce droit et rien d'autre ; un paramètre vide ne laisse rien. Ce qu'on a ajouté au
manifeste d'une carte reste quand un paramètre change.

Dans la carte, `binome.parametres.lire(nom?)` rend les valeurs. Un paramètre qui
change recharge la carte ; son état reste.

**Une carte garde** `modele: { id, version, niveau, empreinte }` et `parametres`.
Quand son code n'est plus celui du modèle (`empreinte`), elle porte la marque
« Modifiée ». Quand le modèle a une version plus récente, elle porte « Version n
disponible » : rien ne change sans un geste, et la mise à jour, qui remplace le
code, laisse l'ancien dans l'historique de la carte. Exception : la carte intacte d'un
plugin que Binome met à jour prend son nouveau code en s'ouvrant ([plugins.md](plugins.md) § 7).

**Un modèle de canevas** a `canevas: { notes, cartes, canevas, cadres }` au
lieu d'un code : des notes, des cartes (`modele`, `titre`, `parametres`, `etat`),
des sous-canevas et des cadres (`titre`, `plie?`, `contenu: { notes, cartes }`), posés d'un coup, en rangées qui tiennent à l'écran. Tout est vérifié
avant d'écrire.

**Un modèle de flux** a `flux` (la définition du flux) et rien d'autre. Ceux gardés
dans `<projets>/.flux` par un Binome plus ancien sont repris à l'ouverture.

## 3. Outils des agents

- `lister_modeles` : une ligne par modèle.
- `lire_modele { modele, code? }` : paramètres et mode d'emploi ; le code sur
  demande.
- `creer_carte { modele, parametres?, titre?, canevas?, x?, y?, largeur?, hauteur? }`.
- `modifier_carte { id, parametres?, mettre_a_jour? }`, avec ses autres champs
  (mais pas `remplacements` et `mettre_a_jour` ensemble).
- `enregistrer_modele { carte, nom, description? }` : dans le projet seulement ;
  le même nom fait une nouvelle version.
- `lire_carte` donne le modèle, les paramètres et le mode d'emploi, et ne répète
  pas un code inchangé.

La consigne du premier tour dit à l'agent de regarder les modèles avant d'écrire
une carte. Un projet archivé refuse tout ce qui écrit.

## 4. Les modèles livrés

**Kanban.** Chaque tâche est une clé d'état `tache:<id>` : `{ titre, detail,
colonne, ordre }`. On la déplace à la souris, au doigt ou aux flèches ; Entrée ou
un clic l'ouvre. Une colonne dont la règle est « réveiller un agent » lui envoie
un message quand une tâche y **arrive**, déplacée par l'humain ou par un autre
agent, page ouverte ou non : c'est le moteur qui suit les tâches. Garde-fous :

- l'agent qui déplace lui-même n'est pas réveillé ;
- cinq réveils par minute et par carte, puis un message le dit ;
- un déplacement par un agent compte dans la limite des échanges entre agents
  (`relayLimit`) ; rien après un arrêt d'urgence ni dans un projet archivé.

Une colonne dont la règle est « la donner à un agent libre » est une file
([file-de-taches.md](file-de-taches.md)) ; le modèle **File de tâches** en a une au
départ. Toute carte dont les paramètres et l'état ont cette forme a ces règles.

**Tableau.** Les lignes sont dans l'état (`ligne:<id>`), ou dans un fichier CSV
(virgule, point-virgule ou tabulation) relu quand il change sur le disque et
enregistré par un bouton, avec l'accord de l'humain ; ou reçues d'un sujet du
bus. Un sujet « publie » envoie `{ colonnes, lignes }` (type `table`) à tout le
projet. La ligne choisie se partage sur le sujet « selection »
(`projet/selection` au départ) : ses ids sont ceux de sa première cellule remplie,
séparés par des virgules, et la ligne d'un élément choisi ailleurs se marque. Un
fichier `.csv` ou `.tsv` déposé dans le canevas s'ouvre ainsi. Entrée descend
d'une ligne et en ajoute une au bout. Un changement venu d'ailleurs ne redessine
pas la cellule en cours de saisie : il paraît quand on la quitte.

**Graphique.** Les données viennent d'un sujet du bus (un point à la fois, types
`valeur` et `mesures`, ou une `table` entière), d'un fichier CSV ou JSON suivi, ou
de l'état (`donnees`, un texte collé). Courbe, barres, aires ou nuage ; laissée
à « auto », la forme suit les données. L'abscisse et les séries se
choisissent par leur nom. Huit séries au plus : la légende les allume et les
éteint, « Valeurs » montre la table.

**Diagramme.** Un texte Mermaid, de l'état (`source`), d'un fichier `.mmd` ou
d'un sujet (type `texte`, en lecture seule), dessiné pendant qu'on l'écrit. Une
erreur dit sa ligne et laisse le dernier bon dessin. Vide, la carte propose un
exemple par genre. Un clic sur un nœud partage son nom et son id sur le sujet
« selection ». Un diagramme ne lance ni script ni lien (`securityLevel: strict`).

**Vue 2D.** Un DXF en texte, un SVG ou une image, suivi quand il change, avec
ses couches. « Mesurer » prend deux points, accrochés aux points
remarquables d'un DXF ; les mesures sont dans l'état (`mesure:<id>`) et partent, si on le
règle, en `table` (Cote, Valeur, Unité). Une image n'a pas d'échelle : « Régler
l'échelle » la donne d'après une longueur connue. Un SVG est montré sans script,
sans geste et sans rien qui vienne d'ailleurs. Un DXF binaire n'est pas lu, et
les hachures ne sont pas dessinées : la carte le dit.

**Vue 3D.** Une pièce ou un assemblage : STEP, IGES et BREP (lus par
OpenCascade dans un ouvrier, la carte reste vive), STL, 3MF, OBJ, glTF et PLY.
On la tourne, on la coupe, on en cache des morceaux, on la mesure entre deux
points (les coins s'accrochent). Relue quand le fichier change, elle garde le
point de vue. Une pièce choisie part par son nom sur « selection ». Les
mesures vont dans l'état et en `table`, comme en 2D. Un STL, un OBJ ou un PLY
n'a pas d'unité : des millimètres, sauf si on en choisit une autre. Un `.gltf`
dont les données sont dans d'autres fichiers est refusé (prendre le `.glb`), et la
coupe montre l'intérieur des faces, sans les remplir.

**Électronique.** Un schéma (`.kicad_sch`) ou un circuit (`.kicad_pcb`) de
KiCad 6 et plus, lu par Binome lui-même. Un schéma ouvre aussi ses feuilles (le
paramètre `feuilles` dit quels fichiers la carte a le droit de lire). Un composant se
cherche par son repère ou sa valeur ; choisi, il part par son repère sur
« selection » : la carte du schéma et celle du circuit se répondent, et le
schéma va à la bonne feuille. La nomenclature part en `table` (Repères,
Quantité, Valeur, Empreinte) sur le sujet `publie`. Un circuit se mesure entre deux
pastilles, trous ou coins. La carte ne modifie pas ces fichiers ; elle ne montre
ni les images d'un schéma, ni les cotes d'un circuit, et écrit à l'endroit les textes du
dos.

**Idées.** Chaque idée est une clé `idee:<id>` : `{ texte, tri, le, brut?,
confiee? }` ; `confiee` retient qu'elle a été confiée à l'agent.

**Quiz et révisions**, **Prédictions**, **Débat.** Pour apprendre sur son projet, l'humain
en juge (voir [apprentissage.md](apprentissage.md)).

Vides, ces cartes disent quoi faire. Une carte qui apparaît avec ses tâches
(copiée, collée, suppression annulée) ne réveille personne.

**Aperçu.** L'application du projet en marche ; pas de code, l'interface la
dessine (voir [apercu.md](apercu.md)).

**Navigateur.** Le vrai navigateur que pilotent les agents, en direct ; pas de
code non plus (voir [navigateur.md](navigateur.md)).

**Appareil électronique.** Un canevas : les tâches, et trois sous-canevas
reliés par le bus. Le schéma, le circuit et la nomenclature ; le brochage, saisi
en Électronique et reçu en Firmware ; les relevés de l'appareil, tracés en direct
depuis `projet/releves` ; le boîtier en 3D et ses cotes.

**Code.** Les fichiers du projet, leurs versions et Git ; pas de code non plus
(voir [code.md](code.md)).

**Croquis.** Une feuille où dessiner à la main, à plusieurs et avec un agent ; pas de
code non plus (voir [reperes.md](reperes.md) § 6).

**Fichier.** N'importe quel fichier du projet, montré comme il faut ; pas de
code non plus (voir [fichier.md](fichier.md)).

**Connaissances.** La recherche dans tout le projet et sa mémoire ; pas de code non
plus (voir [connaissances.md](connaissances.md)).

**Thermique.** La chaleur dans une plaque et ses sources, calculée en direct par un
module Rust ; **Rust (vierge)** est de quoi commencer le sien. Livrés compilés, ils
marchent sans conteneur (voir [rust.md](rust.md)).

## 5. Interface

« Modèle » ouvre la bibliothèque : poser, ou effacer un modèle du projet ou
commun (deux clics). « Réglages », sur une carte, montre ses paramètres, sa mise à jour et
« Garder comme modèle » (du projet, ou de tous les projets).

## 6. API

| Route | Effet |
| --- | --- |
| `GET /api/projects/{id}/modeles` | les modèles, sans leur code |
| `POST /api/projects/{id}/modeles { carte, nom, description?, niveau }` | garde une carte |
| `DELETE /api/projects/{id}/modeles/{niveau}/{modele}` | efface ; les cartes restent |
| `POST …/modeles/{niveau}/{modele}/poser { canevas, x, y }` | `{ elements }` |
| `POST /api/projects/{id}/cartes/{carte}/modele { parametres?, maj? }` | règle ou met à jour |
| `GET /api/projects/{id}/cartes/{carte}/fichiers/proposer?motif=` | `{ fichiers }` : ceux que les réglages proposent |

## Limites

- Un paramètre se vérifie avec le schéma d'aujourd'hui du modèle, même si la
  carte a encore le code d'une version passée.
- Un modèle de canevas ne s'enregistre pas depuis l'interface.
- « Lancer un flux » à l'arrivée d'une tâche vient avec le chantier 11, les
  vues 3D et l'électronique avec 13c.

## Tests

Unitaires (`binome-core`, `modeles`) : paramètres, manifeste, copie, mise à jour,
canevas, arrivées. Intégration (`tests/chat/modeles.rs`) : outils, routes, règles
du kanban, garde-fous, redémarrage. Navigateur (`e2e/modeles.spec.ts`) : kanban à
la souris et au clavier, réglages, CSV, cartes reliées de deux sous-canevas ;
(`e2e/cartes-dessin.spec.ts`) Graphique, Diagramme et Vue 2D sur de vrais fichiers ;
(`e2e/cartes-3d.spec.ts`) un assemblage STEP, un STL, et l'ouvrier qui ne sort pas ;
(`e2e/cartes-electronique.spec.ts`) un schéma, sa feuille et son circuit.
