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
    "reglages": { "tryFirst": true },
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
  comme modèles du projet, et ses flux.
- `flux` : les ids des flux qu'une option ajoute ([flux.md](flux.md)) : ceux que le
  modèle porte dans `modeles`, sinon ceux livrés avec Binome. Un modèle qui en
  nomme un autre est ignoré.
- `reglages` : les réglages d'apprentissage qu'une option allume (`explainLevel`,
  `tryFirst`, `confidenceBadge`, voir [apprentissage.md](apprentissage.md)), et aucun
  autre. Un réglage que le projet a déjà choisi ne change pas.
- Un agent a un nom et une consigne (son rôle), rien d'autre : un champ inconnu
  (réseau, approbation…) rend le modèle illisible. Un modèle gardé est vérifié à
  chaque lecture, et ne prend jamais l'id d'un modèle livré.
- Au plus 1000 éléments, 10 canevas l'un dans l'autre, 5 Mo.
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
| Conception logicielle | **Code et Git**, **Aperçu de l'application**, **Architecture** (diagrammes), Qualité (flux de vérification ; Juges avant de finir, Vérifier après un commit, Compiler puis montrer), Agent relecteur |
| Conception hardware | **Électronique** (Simulation des signaux, Simulation RF), **Mécanique et assemblage 3D** (Simulation thermique, Simulation de fluides), **Firmware** |
| Jeu vidéo | **Conception** (idées, règles, niveaux), **Code et aperçu**, Graphismes et sons, Équilibrage |
| Apprentissage | **Plan et suivi**, **Comprendre** (**Explications pas à pas**, **Essaie d'abord**, Badge de confiance, Débat, Rituels), Mathématiques, Langue vivante, Programmation |

Une simulation pose un sous-canevas prêt à recevoir ses résultats (graphiques à
l'écoute, table des paramètres, une note qui dit quoi demander à l'agent). Binome
n'embarque aucun simulateur, et la description le dit.

Chaque carte posée sert : pas de carte dont l'agent ou l'humain ne saurait que
faire. Une note courte par sous-canevas dit par où commencer.

## 3. Création et ajout

Le projet retient ce qu'il a reçu (`modeleDeProjet: { id, nom, version, options,
autres? }`, dans son document ; `autres` : les options prises à d'autres modèles,
par id). Une option déjà posée ne se repose pas ; si l'humain le demande
(`encore`), ce qui en a été effacé revient, le reste n'est pas doublé.

Ajouter une option à un projet existant pose ce qui manque : un sous-canevas de
même nom reçoit les cartes en plus, à une place libre. Une carte est déjà là si
une carte du même modèle a le même titre, même réglée autrement depuis. Les
notes et les cartes du modèle hors options ne se posent qu'à la création.

L'ajout s'annule comme un seul geste : canevas, flux et options retenues. Les
agents ajoutés et les réglages allumés, eux, restent (ils sont dans les réglages du projet). Ils
prennent le harness par défaut, sinon celui du premier agent du projet ; sans
l'un ni l'autre, ils ne sont pas ajoutés. Un nom déjà pris n'est pas dupliqué, un
flux non plus. Le rôle d'un agent devient sa consigne, qui s'ajoute à celle du
projet ([conversation.md](conversation.md)) ; il hérite de tout le reste. Un flux garde
ses agents s'ils sont dans le projet ; sinon il est confié au premier.

**Garder un projet comme modèle.** Les notes, les cartes (modèle, titre,
paramètres) et les sous-canevas ; chaque sous-canevas du premier niveau
devient une option pré-cochée. L'état des cartes (tâches, lignes) n'est gardé
que si on le demande. Ni messages, ni fichiers, ni secrets, ni réglages, ni
droits accordés ; les secrets du coffre sont masqués. Les agents n'y
sont pas non plus. Chaque flux du projet devient une option, pas cochée, sans ce qui
n'existe que dans ce projet ; un flux d'agent pas encore validé n'y est pas. Les places sont recalculées, dans l'ordre de
lecture. Une carte écrite ou changée dans le projet est jointe au modèle, sans
ses liens avec d'autres éléments (`lit`, `modifie`) ; reposée, elle redemande
l'accès au réseau. Le même nom fait une nouvelle version.

## 4. Outils des agents

- `lister_options` : le modèle du projet et ceux qui existent, leurs options, celles
  déjà posées.
- `appliquer_option { modele?, option }` : propose l'ajout. Par défaut l'humain
  valide ; le réglage `projectOptions` (`demander`, `autoriser`, `refuser`) se
  règle pour l'application, le projet et l'agent. Il reprend les approbations de
  Binome ([securite.md](securite.md)), catégorie `projectOptions`. Un flux ainsi
  ajouté suit en plus la règle des flux d'agent : par défaut, l'humain le valide
  avant sa première exécution.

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
| `GET /api/modeles-de-projet` | `[{ id, nom, version, description, livre, options }]`, options : `[{ id, nom, description, coche, agents: [nom], flux: [nom], reglages: [en mots], options }]` |
| `POST /api/modeles-de-projet/apercu { modele, options }` | `Plan` |
| `DELETE /api/modeles-de-projet/{id}` | efface un modèle gardé ; 403 pour un livré |
| `POST /api/projects { name, modele?, options? }` | crée ; sans `options` : les pré-cochées ; des options sans modèle : 400 |
| `GET /api/projects/{id}/modele-de-projet` | `{ id, nom, version, options, autres? } \| null` |
| `POST /api/projects/{id}/options { modele, options, encore? }` | `{ elements, agents, flux, reglages, avant, apres }` ; 409 si le projet a déjà tout, 403 s'il est archivé |
| `POST /api/projects/{id}/modele-de-projet { nom, description, etat }` | garde le projet comme modèle : `{ id, version }` |

`Plan` : `{ largeur, hauteur, boites: [{ x, y, w, h, genre, titre, modele, plan }] }` ;
`genre` : `note`, `carte`, `canevas` ou `cadre` ; `plan` : celui du sous-canevas ou
du cadre (son coin à 24 px du bord gauche du cadre, 68 px sous son haut), sinon
`null` ; `plie: true` pour un cadre plié.
`elements` : les ids posés ; `agents` et `flux` : les noms ajoutés ; `avant` et
`apres` : les versions du document autour de l'ajout (comme le message
`ecriture`), pour l'annuler. Un modèle inconnu : 404. Les erreurs sont en
français, en texte.

## Tests

Unitaires : chaque modèle livré, avec toutes ses cases puis aucune, pose le
canevas attendu ; fusion des sous-canevas ; options inconnues ou sans leur
parent ; aller-retour d'un projet gardé. Intégration : routes, outils, approbation.
Navigateur : un projet hardware avec une sous-option, un projet vierge en deux
gestes, une option ajoutée puis annulée, un projet gardé puis repris.
