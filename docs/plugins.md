# Les plugins

Un plugin est un dossier qui ajoute des choses à Binome : des modèles de cartes,
de canevas et de flux, des rôles, et de gros fichiers (JavaScript, WASM, polices)
servis à ses cartes. Il n'ajoute aucun moteur d'exécution et ne change ni
l'interface, ni les réglages, ni un autre plugin.

## 1. Le paquet

Un dossier au format ouvert [Agent Plugins](https://agent-plugins.org) (1.0 et
1.1), avec une part propre à Binome. Le fichier `.binome-plugin` est ce dossier
en zip ; un dossier unique à la racine du zip (l'archive d'un dépôt) est accepté.

```text
plugin.json                       le manifeste
io.github.fnyaker.binome/
  modeles/<id>/modele.json        un modèle (docs/modeles.md), sans son code
  modeles/<id>/carte.{html,css,js,rs}
  flux/<id>.json                  un flux (docs/flux.md)
  roles/<id>.json                 un rôle : name, prompt, readOnly
  fichiers/…                      servis tels quels aux cartes du plugin
mcp.json                          des outils pour les agents, voir § 8
skills/<nom>/SKILL.md             lus et montrés, pas encore donnés aux agents
```

```json
{
  "$schema": "https://agent-plugins.org/schemas/1.1.0/plugin.schema.json",
  "name": "meteo", "version": "1.2.0", "description": "Le temps qu'il fait.",
  "author": { "name": "Léa" }, "license": "MIT",
  "extensions": { "io.github.fnyaker.binome": { "format": 1, "binome": ">=0.1" } }
}
```

- `name` : 64 caractères au plus, `a-z 0-9 - .`, sans `--` ni `..`, une lettre ou
  un chiffre aux deux bouts. `version` est demandée par Binome.
- `format` : 1. Un format plus grand, ou un Binome trop ancien : refusé, avec la
  raison. Une clé inconnue est ignorée et dite.
- `hooks.json` est ignoré, et dit : Binome n'exécute rien au nom d'un plugin.
- `ouvre` (facultatif) : les fichiers que ses cartes ouvrent, voir § 6.
- Un modèle s'appelle `plugin:id` (`meteo:carte`). Un canevas du plugin nomme ses
  cartes par leur seul `id`.
- Un modèle illisible fait refuser le paquet : rien ne s'installe à moitié.

L'**empreinte** (SHA-256) porte sur le contenu : chaque chemin, son droit
d'exécution et ses octets. Le même dossier a la même empreinte, zippé ou non.

## 2. Installer, allumer

1. **Examiner** un fichier, une adresse `https` ou un dossier du PC. Le paquet est
   vérifié comme un projet importé (chemins, liens, doublons, tailles) et mis de
   côté. Rien n'est encore installé.
2. **Installer** après avoir lu sa fiche : auteur, licence, poids, contenu, et ce
   que ses cartes pourront demander. Seul l'humain installe.
3. Installé, il est **éteint partout**. On l'allume dans un projet, ou dans tous.
   Un projet peut l'éteindre pour lui seul.

Un plugin n'ouvre aucun droit : ses cartes ont le bac à sable de toutes les
cartes, et demandent le réseau une par une.

Sur le disque : `<projets>/.plugins/<nom>/<empreinte>/` (`fiche.json`,
`contenu/`), jamais modifié. Ce qui attend un accord est dans
`.plugins/.attente/<empreinte>/`, sept jours au plus. Allumés partout :
`.plugins/.partout.json`. Dernier catalogue lu : `.plugins/.catalogue.json`.

Les sauvegardes d'un projet disent quels plugins il retient, sans leur contenu.

**Versions** : un projet retient le nom, la version et l'empreinte. Plusieurs
versions vivent côte à côte ; installer la nouvelle ne change aucun projet, sauf
pour un plugin proposé, que Binome met à jour (§ 7).
**Retirer** un plugin n'efface rien dans les projets : ses cartes gardent leur
état et montrent « Plugin manquant » jusqu'à ce qu'il revienne.

## 3. Les fichiers d'un plugin

La carte d'un plugin qui a des `fichiers/` reçoit la clé de manifeste
`"plugin": "<nom>"`, mise par Binome. Son code les joint ainsi :

```js
const app = await import(binome.plugin.adresse("app.js"));
await app.default(binome.plugin.adresse("app_bg.wasm"));
```

`adresse(chemin)` rend une adresse de l'origine des cartes,
`/p/<jeton>/<empreinte>/<chemin>`, valable pour cette carte, tant que le plugin
est allumé dans son projet. Une page ouverte avant une mise à jour garde les
fichiers de sa version. La CSP laisse alors la carte joindre sa propre origine,
et rien de plus. `binome.plugin` vaut `null` sans plugin.

## 4. Avec un projet

**Exporter** : une ligne par plugin dont le projet se sert (une carte ou un modèle
du projet en vient, ou il est allumé dans ce projet), cochée d'office, avec son
poids. Il est dans `plugins/<nom>/` du fichier, à l'octet près. Décoché, ou sans
licence qui permette de le donner, seuls partent son nom, sa version, son
empreinte et son adresse. Le fichier passe en `version` 2 seulement s'il parle de
plugins ; sans plugin, un ancien Binome l'ouvre encore.

**Importer** :

| Ici | Ce qui se passe |
| --- | --- |
| La même empreinte est installée | elle sert, allumée dans ce projet |
| Absent, ou une autre version | mis de côté ; une fiche propose de l'installer |
| Même version, autre contenu | dit ; les deux peuvent vivre côte à côte |
| Pas dans le fichier | nommé, avec son adresse s'il en a une |
| Refusé | le projet s'ouvre quand même, avec « Plugin manquant » |

Un plugin reçu ainsi n'est allumé que dans ce projet. Une empreinte qui ne
correspond pas au contenu : le plugin est laissé de côté, et c'est dit.

## 5. Les routes

Toutes sous l'origine de l'interface, jeton exigé. Depuis un appareil associé,
celles qui changent quelque chose demandent « Peut changer les réglages », sauf
`dossier`, qui ne marche que sur le PC.

| Route | Effet |
| --- | --- |
| `GET /api/plugins` | `{ plugins: Vu[] }`, installés, toutes versions |
| `POST /api/plugins/examiner` (le fichier) | `Examen` |
| `POST /api/plugins/adresse { adresse }` | `Examen` |
| `POST /api/plugins/dossier { chemin }` | `Examen` |
| `POST /api/plugins/installer { empreinte, projet? }` | `Vu` ; allumé dans le projet donné |
| `DELETE /api/plugins/attente/{empreinte}` | oublie un paquet examiné |
| `DELETE /api/plugins/{nom}/{empreinte}` | retire cette version |
| `PUT /api/plugins/{nom}/partout { empreinte \| null }` | l'allume dans tous les projets, ou plus |
| `POST /api/plugins/{nom}/{empreinte}/roles` | ajoute ses rôles aux réglages : `{ ajoutes: string[] }` |
| `GET /api/plugins/{nom}/{empreinte}/icone` | son image, ou 404 |
| `GET /api/projects/{id}/plugins` | `{ plugins: DuProjet[] }` |
| `PUT /api/projects/{id}/plugins/{nom} { empreinte?, allume }` | l'allume, l'éteint ou change sa version dans ce projet |
| `DELETE /api/projects/{id}/plugins/{nom}` | le projet n'en dit plus rien : il suit « partout » |

```ts
interface Fiche { nom: string; version: string; empreinte: string; description: string;
  auteur: string; licence: string; site: string; adresse?: string;
  poids: number; fichiers: number; redistribuable: boolean; icone: boolean;
  modeles: { id: string; nom: string; description: string; genre: "carte" | "canevas" | "flux" }[];
  roles: string[]; methodes: string[]; serveurs: string[];
  /** Ce que ses cartes demanderont, en clair ; vide : rien. */
  droits: string[];
  /** Ce que Binome a ignoré, et pourquoi. */
  remarques: string[]; }
interface Vu extends Fiche { le: string; partout: boolean; projets: { id: string; nom: string }[];
  /** Il vient du catalogue de Binome, qui le met à jour. */
  suivi: boolean; }
interface Examen { plugin: Fiche;
  /** `remplace` : la nouvelle version d'un plugin proposé ; ses projets le suivront. */
  deja: null | "identique" | "autre-version" | "autre-contenu" | "remplace" }
interface DuProjet { nom: string; version: string; empreinte: string; adresse?: string;
  allume: boolean; /** suit « partout » */ herite: boolean; utilise: boolean;
  etat: "pret" | "en-attente" | "absent"; fiche?: Fiche; }
```

`etat` : `en-attente`, le paquet est là, à installer ; `absent`, il faut le
fichier ou l'adresse. Une erreur est un texte clair, à montrer tel quel.

L'adresse d'une carte (`GET …/cartes/{carte}/adresse`) a en plus
`plugin: null | { nom, etat: "pret" | "eteint" | "en-attente" | "absent" }` ; si ce
n'est pas `pret`, l'interface montre « Plugin manquant » à la place de la page.

L'import d'un projet rend en plus `plugins: DuProjet[]`, et l'export prend
`plugins=nom,nom` (absent : tous ceux que leur licence permet de donner).

## 6. Ouvrir un fichier avec un plugin

```json
"ouvre": [{ "motif": "**/*.xlsx", "modele": "classeur", "parametre": "fichier" }]
```

`modele` est l'id d'une carte du plugin, `parametre` un de ses paramètres de sorte
`fichier`. 50 règles au plus ; une règle fausse fait refuser le paquet.

Dans une carte Fichier ou Image, « Ouvrir avec » propose les cartes des plugins allumés,
puis celles des plugins proposés (§ 7) qui ne sont pas encore là. Choisir pose la
carte à côté, avec ce fichier. La première carte reste : elle montre, le plugin modifie.

`GET /api/projects/{id}/plugins/ouvrir?chemin=notes/a.xlsx` :

```ts
{ avec: { plugin: string; titre: string; modele: string; parametre: string;
  etat: "pret" | "eteint" | "a-telecharger"; poids?: number }[] }
```

`titre` : le nom du modèle (`pret`, `eteint`) ou du plugin proposé. `poids` : ce qui
sera téléchargé, en octets. `eteint` : installé, à allumer dans ce projet.

## 7. Les plugins proposés

Binome connaît quelques plugins sans les contenir : un catalogue dit leur nom, leur
version, leur empreinte, leur adresse, leur poids et les fichiers qu'ils ouvrent.
Rien ne se télécharge avant qu'on le demande ; ce qui arrive doit avoir l'empreinte
annoncée, sinon il est refusé. Ils s'installent ensuite comme les autres, avec leur
fiche.

Le catalogue est `catalogue.json` dans la release `plugins` de `fnyaker/binome`,
remplie par `plugins/artcraft/` (voir son LISEZ-MOI). Il est relu avec la
vérification du jour ([entretien.md](entretien.md) § 2) et gardé sur le disque ;
avant la première lecture, celui compilé dans le moteur (`plugins/catalogue.json`)
sert. Une ligne dont l'adresse n'est pas dans la même release est ignorée.

`BINOME_MAJ_PLUGINS=<adresse>` remplace l'adresse de la release ;
`BINOME_PLUGINS_PROPOSES=<fichier>` donne un autre catalogue, jamais relu en ligne.

**Mise à jour** : un plugin installé depuis le catalogue passe seul à la version
suivante, après la vérification du jour.

- Les projets, et « partout », qui étaient sur la version remplacée prennent la
  nouvelle. Un projet mis exprès sur une plus ancienne y reste.
- Une carte dont personne n'a changé le code prend celui de la nouvelle version à
  sa prochaine ouverture, sans toucher à son état. Si son manifeste changerait,
  elle garde le sien et attend un geste, comme pour tout modèle.
- La version remplacée reste, pour y revenir depuis les réglages du projet. Les
  plus anciennes, dont aucun projet ne se sert, sont retirées.
- Une version qui demande **plus de droits** (droits des cartes, outils MCP ou
  méthodes) ne s'installe pas : elle attend, la cloche le dit, et sa fiche nomme ce
  qui s'ajoute.
- Un plugin venu d'un fichier, d'un dossier ou d'une autre adresse n'est jamais
  mis à jour ainsi, même s'il porte le même nom.
- « Chercher des mises à jour » éteint : rien ne se lit ni ne change.

`GET /api/plugins` rend en plus `proposes: { nom, titre, version, empreinte,
description, licence, poids, installe: boolean, enPlus: string[] }[]` ; `enPlus` :
ce que la version qui attend demande de plus.
`POST /api/plugins/proposes/{nom}` télécharge et rend un `Examen`.
Sans Internet, l'erreur le dit et rien ne change.

## 8. Des outils pour les agents

Le `mcp.json` d'un plugin, au format Agent Plugins, décrit des serveurs MCP. Quand
le plugin est allumé dans un projet, ses agents les reçoivent avec ceux de
l'humain ([serveurs-mcp.md](serveurs-mcp.md)), et leur session repart au message
suivant. Réglages du projet, « Serveurs MCP » : on décoche les agents qui n'en
veulent pas. Un serveur de l'humain du même nom l'emporte.

- Ils ne tournent que **dans le conteneur de l'agent**, au serveur, avec son réseau.
  Un agent « Sur le PC » ne les a pas : un plugin ne lance rien sur l'ordinateur.
- Le dossier du plugin est monté en lecture seule sur `/plugins/<nom>`.
- `command` est un programme de l'image (`uvx`) ou un fichier du plugin
  (`./outils/radar`), qui part de `cwd`, sinon du dossier du plugin.
- `${PLUGIN_ROOT}` et `${PLUGIN_DATA}` valent dans `args`, `env` et `cwd` ;
  `PLUGIN_DATA` est gardé d'une session à l'autre. Binome ajoute `BINOME_PROJET`,
  le dossier de travail.
- Laissés de côté, et dits sur la fiche : un serveur à une adresse (à ajouter
  soi-même), et celui qui demande un secret du projet (`${secret:…}`).
- Un programme compilé vaut pour un processeur : à son lanceur de le vérifier.
