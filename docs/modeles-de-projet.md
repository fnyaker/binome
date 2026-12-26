# Modèles de projet à cocher

À la création, l'humain part d'un projet vierge (le défaut) ou d'un modèle, dont il
coche ce qu'il veut. Un modèle de projet n'invente rien : il pose des cartes et des
sous-canevas d'après les modèles de cartes ([modeles.md](modeles.md)), et peut
ajouter des agents et des flux. Tout se modifie et s'efface ensuite.

## 1. Ce que contient un modèle

Un fichier JSON, `crates/binome-core/projets/<id>.json` pour les livrés,
`<projets>/.modeles-de-projet/<id>.json` pour ceux que l'humain garde.

```json
{
  "id": "hardware", "nom": "Conception hardware", "version": 1,
  "description": "Une phrase.",
  "contenu": { "notes": [], "cartes": [], "canevas": [] },
  "options": [{
    "id": "electronique", "nom": "Électronique", "description": "Une phrase.", "coche": true,
    "contenu": {}, "agents": [{ "nom": "Électronicien", "consigne": "…" }], "flux": ["<id>"],
    "options": [{ "id": "rf", "nom": "Simulation RF", "coche": false }]
  }],
  "modeles": []
}
```

- `contenu` a la forme d'un modèle de canevas (modeles.md § 2).
- Une option a au plus un niveau de sous-options. Une sous-option demande son
  option ; décocher l'option décoche les siennes. Une option se désigne par
  `electronique` ou `electronique/rf`.
- `modeles` : les cartes faites maison d'un modèle gardé, ajoutées au projet
  comme modèles du projet.
- Pré-coché : ce qui sert presque toujours. Jamais ce qui est lourd (une simulation),
  ni les agents en plus.

**Composer.** Le résultat est le contenu du modèle, puis celui de chaque option
cochée, dans l'ordre du modèle. Deux sous-canevas du même nom, au même
niveau, n'en font qu'un : une sous-option ajoute ainsi ses cartes à côté de
celles de son option. Deux cartes de même modèle, même titre et mêmes
paramètres n'en font qu'une. Tout est vérifié avant d'écrire ; une erreur ne laisse
pas de projet à moitié fait.

## 2. Les modèles livrés

| Modèle | Options (en gras : pré-cochées) |
| --- | --- |
| Conception logicielle | **Code et Git**, **Aperçu de l'application**, **Architecture** (diagrammes), Qualité (flux de vérification), Agent relecteur |
| Conception hardware | **Électronique** (Simulation des signaux, Simulation RF), **Mécanique et assemblage 3D** (Simulation thermique, Simulation de fluides), **Firmware** |
| Jeu vidéo | **Conception** (idées, règles, niveaux), **Code et aperçu**, Graphismes et sons, Équilibrage |
| Apprentissage | **Plan et suivi**, Mathématiques, Langue vivante, Programmation |

Une simulation pose un sous-canevas prêt à recevoir ses résultats (graphiques à
l'écoute, table des paramètres, une note qui dit quoi demander à l'agent). Binome
n'embarque aucun simulateur, et la description le dit.

Chaque carte posée sert : pas de carte dont l'agent ou l'humain ne saurait que
faire. Une note courte par sous-canevas dit par où commencer.

## 3. Création et ajout

Le projet retient ce qu'il a reçu (`modeleDeProjet: { id, nom, version, options }`,
dans son document). Une option déjà posée ne se repose pas ; elle peut
l'être de nouveau si l'humain le demande.

Ajouter une option à un projet existant pose ce qui manque : un sous-canevas de
même nom reçoit les cartes en plus, à une place libre. L'ajout s'annule comme
un seul geste. Les agents ajoutés prennent le harness par défaut ; un nom déjà
pris n'est pas dupliqué.

**Garder un projet comme modèle.** Les notes, les cartes (modèle, titre,
paramètres) et les sous-canevas ; chaque sous-canevas du premier niveau
devient une option pré-cochée. L'état des cartes (tâches, lignes) n'est gardé
que si on le demande. Ni messages, ni fichiers, ni secrets, ni réglages, ni
droits accordés ; les secrets du coffre sont masqués.

## 4. Outils des agents

- `lister_options` : le modèle du projet et ceux qui existent, leurs options, celles
  déjà posées.
- `appliquer_option { modele?, option }` : propose l'ajout. Par défaut l'humain
  valide ; le réglage `projectOptions` (`demander`, `autoriser`, `refuser`) se
  règle pour l'application, le projet et l'agent. Il reprend les approbations de
  Binome ([securite.md](securite.md)).

## 5. Interface

« Nouveau projet » ouvre un écran : le nom, les modèles à gauche (« Projet
vierge » d'abord, choisi), les cases à droite avec leur phrase, l'aperçu du
canevas obtenu dessous. Entrée crée. Créer un projet vierge reste aussi rapide
qu'avant : un nom, Entrée.

L'aperçu est un dessin fait des vraies places : une boîte par carte avec son
icône et son titre, les sous-canevas avec leur contenu en petit. Au téléphone, tout
tient en une colonne.

Dans un projet, « Ajouter au projet… » (menu du canevas) montre les options
pas encore posées. « Garder comme modèle de projet… » est dans les réglages du
projet. Un modèle gardé s'efface en deux clics.

## 6. API

| Route | Effet |
| --- | --- |
| `GET /api/modeles-de-projet` | `[{ id, nom, version, description, livre, options }]`, options : `[{ id, nom, description, coche, agents: [nom], flux: [nom], options }]` |
| `POST /api/modeles-de-projet/apercu { modele, options }` | `Plan` |
| `DELETE /api/modeles-de-projet/{id}` | efface un modèle gardé ; 403 pour un livré |
| `POST /api/projects { name, modele?, options? }` | crée ; sans `options` : les pré-cochées |
| `GET /api/projects/{id}/modele-de-projet` | `{ id, nom, version, options } \| null` |
| `POST /api/projects/{id}/options { modele, options, encore? }` | `{ elements, agents, flux }` |
| `POST /api/projects/{id}/modele-de-projet { nom, description, etat }` | garde le projet comme modèle |

`Plan` : `{ largeur, hauteur, boites: [{ x, y, w, h, genre, titre, modele, plan }] }` ;
`genre` : `note`, `carte` ou `canevas` ; `plan` : celui du sous-canevas, sinon `null`.
Les erreurs sont des phrases en français, en texte.

## Tests

Unitaires : chaque modèle livré, avec toutes ses cases puis aucune, pose le
canevas attendu ; fusion des sous-canevas ; options inconnues ou sans leur
parent ; aller-retour d'un projet gardé. Intégration : routes, outils, approbation.
Navigateur : un projet hardware avec une sous-option, un projet vierge en deux
gestes, une option ajoutée puis annulée, un projet gardé puis repris.
