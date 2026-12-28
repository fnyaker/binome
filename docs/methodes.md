# Méthodes : des manières de faire standardisées

Une **méthode** est une fiche courte : « comment on s'y prend ici pour ce genre
de tâche » (présenter un cours, corriger un bug, aider à choisir). Elles sont
rangées pareil dans tous les projets, et Binome les signale à l'agent au moment
où elles servent, sans tout lui faire lire au départ. Rien n'y est propre à un
métier : ce sont les fiches qui le sont.

Ce qui va ailleurs : une règle toujours vraie, dans la consigne ; une décision,
dans la mémoire du projet ([connaissances.md](connaissances.md) § 4) ; des
étapes obligatoires, dans un flux ([flux.md](flux.md)).

## 1. Une méthode est un dossier

Format ouvert [Agent Skills](https://agentskills.io/specification.md) :
`<nom>/SKILL.md`, et à côté ce qu'elle cite (`scripts/`, `references/`…), que
Binome ne touche jamais.

```markdown
---
name: expliquer
description: Présenter un cours ou une notion pour qu'elle se comprenne.
metadata:
  binome-mots: "explique, c'est quoi, j'ai rien compris, notion, théorème"
  binome-quand: "outil:creer_carte"
  binome-rigueur: "rappeler"
---
1. Demande ce que la personne sait déjà…
```

- `name` : 1 à 64 minuscules, chiffres et tirets (ni au bord, ni doublés), le
  nom du dossier. `description` : 1 à 1 024 caractères. Texte : 40 000 au plus.
- `binome-mots` : mots et bouts de phrases qu'on emploie en demandant cela, les
  plus parlants d'abord, séparés par des virgules (100 au plus, 60 caractères
  chacun).
- `binome-quand` : outils de Binome qui la déclenchent (`outil:<nom>`, séparés
  par des virgules, 10 au plus).
- `binome-rigueur` : `rappeler` (défaut : le texte arrive avec la réponse de
  l'outil) ou `proposer` (l'outil ne donne que son nom).
- Toute autre clé est gardée telle quelle.

## 2. Où elles vivent

Une liste de **sources**, de la plus proche à la plus lointaine. À nom égal, la
plus proche gagne ; les autres sont dites « remplacées ».

| Source | Dossier | Qui écrit |
| --- | --- | --- |
| `projet` | `.agents/skills/` du dossier de travail | l'humain, les agents |
| `commun` | `methodes/fiches/` à côté des projets : tous les projets de ce Binome | l'humain, les agents avec accord |
| `livree` | dans Binome | personne : la modifier en fait une copie dans le projet |

Une source de plus (les plugins, plus tard, en lecture seule, noms
`plugin:nom`) s'ajoute à cette liste sans changer le reste. 200 méthodes au
plus par source.

**Écrite ailleurs.** Binome retient l'empreinte du dossier de chaque méthode
qu'on écrit avec lui. Une méthode qui arrive avec un dépôt cloné, ou qui a
changé sans passer par lui (scripts compris), est « à relire » : elle n'est ni
signalée ni donnée tant que l'humain ne l'a pas acceptée dans la carte. Le
harness peut lire ce dossier de lui-même : cela, Binome ne l'empêche pas. Un
lien symbolique, un dossier de plus de 200 fichiers ou de 5 Mo se refusent.

**Versions.** Chaque écriture et chaque retrait par Binome gardent la version
d'avant (20 par méthode), qu'un clic remet. Empreintes, versions, méthodes
coupées et compte des lectures sont hors du dossier de travail, chez Binome.

## 3. Quand l'agent la reçoit

1. **Au début de la session**, et de nouveau après un compactage : l'index, une
   ligne par méthode (nom, description), celles du projet d'abord, 6 000
   caractères au plus. Ce qui n'y tient pas se trouve avec `chercher_methode`.
2. **Avec chaque demande** : les noms des plus proches, cinq au plus et jamais
   plus de la moitié. Le modèle ouvre celles qui servent. Une méthode déjà lue
   dans la session n'est pas redite, sauf si elle a changé ; une méthode que
   l'index n'a pas montrée vient avec sa description. Une étape de flux et une
   commande du harness n'ont rien de cela.
3. **Avec un outil** : la première fois de la session que l'agent réussit un
   outil cité dans `binome-quand`, la méthode suit la réponse (rigueur § 1).
   Binome ne peut le faire que pour ses propres outils.
4. **Quand il la demande** : `lire_methode`.

**Le classement** est hybride, en Rust : la proximité de sens entre la demande
et « description + quinze premiers mots », plus 0,1 × min(score des mots / 6, 1).
Le score d'une expression trouvée est `ln(1 + n / méthodes qui l'ont)` ×
nombre de mots. Sans modèle de sens (pas installé, ou `knowledgeModel` à
`off`), les mots seuls, et une méthode sans aucun mot commun n'est pas citée.
Mesuré sur 160 messages et 20 fiches : la bonne dans les cinq premières 89 fois
sur 100, contre 80 pour le sens seul et 69 pour les mots seuls ; 27 ms par
message sur 4 cœurs, 44 ms sur un. Un seuil de ressemblance fait plus de mal
que de bien.

**Le modèle de sens** ([connaissances.md](connaissances.md) § 2) se charge à
l'ouverture du projet (environ une seconde, en arrière-plan) et reste en
mémoire tant qu'une page montre un projet ; ensuite, il part après cinq minutes.

## 4. Les outils des agents

| Outil | Effet |
| --- | --- |
| `chercher_methode` | les plus proches d'une question ; sans question, toutes |
| `lire_methode` | le texte d'une méthode, et la liste de ses fichiers |
| `ecrire_methode` | la crée ou la change ; ce qu'on ne donne pas reste ; `ajouter_mots` complète la liste d'une méthode que le classement a ratée |
| `retirer_methode` | la retire du projet, ou de tous |

`pour: "projet"` (défaut) ou `"tous"`. Changer pour le projet une méthode
commune ou livrée en fait une copie dans le projet. Un agent en lecture seule ou
un projet archivé ne les écrivent pas.

## 5. Réglages

| Réglage | Défaut | Niveaux | Valeurs |
| --- | --- | --- | --- |
| Méthodes données aux agents (`methods`) | oui | application, projet, agent | oui, non |
| Méthodes du projet écrites par les agents (`projectMethods`) | `autoriser` | application, projet, agent | `demander`, `autoriser`, `refuser` |
| Méthodes de tous les projets écrites par les agents (`sharedMethods`) | `demander` | application, projet, agent | `demander`, `autoriser`, `refuser` |

« Demander » passe par les approbations de Binome ([securite.md](securite.md)),
catégories `projectMethod` et `sharedMethod` : la carte montre le texte entier.

La **consigne** d'un projet ou d'un agent s'ajoute à celle de l'application,
elle ne la remplace plus ; en cas de désaccord, la plus proche l'emporte.

## 6. La carte Méthodes

Modèle `methodes` (manifeste `{ "methodes": true }`), dessinée par l'interface :

- la liste, avec un filtre, l'origine de chacune et ce qui a servi (combien de
  fois, quand, à qui, environ combien de jetons) ;
- une méthode ouverte : la lire, la changer, voir et remettre ses versions, la
  couper pour ce projet, la copier vers le projet ou tous les projets, la
  retirer (annulable) ;
- « À relire » en tête quand une méthode vient d'ailleurs, avec son texte et
  ses fichiers avant d'accepter ;
- sans modèle de sens, de quoi l'installer ; vide, de quoi en écrire une.

## 7. API

Sous `/api/projects/{id}/methodes`, jeton exigé :

```ts
type Source = "projet" | "commun" | "livree";
type Methode = {
  source: Source; nom: string; description: string;
  mots: string[]; outils: string[]; rigueur: "rappeler" | "proposer";
  remplacee: boolean;       // une source plus proche a le même nom
  coupee: boolean;          // pour ce projet, par nom
  aRelire: boolean;         // écrite ailleurs, pas encore acceptée
  probleme: string | null;  // illisible : pourquoi ; le reste est alors vide
  fichiers: string[];       // à côté de SKILL.md
  empreinte: string;        // du dossier entier
  jetons: number;           // environ
  servie: { fois: number; quand: string; agent: string } | null;
};
type Version = { id: string; quand: string; auteur: string };
type Entiere = Methode & {
  texte: string;            // sans l'en-tête
  brut: string;             // SKILL.md tel quel : ce qu'on relit avant d'accepter
  versions: Version[];      // la plus récente d'abord
};
type Saisie = {
  description: string; mots: string[]; outils: string[]; rigueur: "rappeler" | "proposer";
  texte: string; empreinte: string | null; // celle qu'on a lue ; null : elle n'existe pas encore
};
type Etat = {
  actif: boolean;           // le réglage `methods` du projet
  sens: "absent" | "installation" | "pret" | "eteint";
  outils: { nom: string; libelle: string }[]; // de quoi choisir un déclencheur
  methodes: Methode[];      // sources dans l'ordre, puis par nom
  retirees: { source: Source; nom: string; version: Version }[]; // encore remettables
};
```

| Route | Rôle |
| --- | --- |
| `GET` (sans rien après) | `Etat` |
| `GET {source}/{nom}` | `Entiere` |
| `PUT {source}/{nom}` corps `Saisie` | l'écrit, rend `Entiere` ; 409 si elle a changé depuis |
| `DELETE {source}/{nom}` | la retire, rend `{ version: Version }` : de quoi la remettre |
| `POST {source}/{nom}/coupee` corps `{ coupee }` | `Etat` |
| `POST {source}/{nom}/accepter` corps `{ empreinte }` | `Entiere` ; 409 si elle a changé depuis |
| `POST {source}/{nom}/copier` corps `{ vers: Source }` | `Entiere` de la copie, dossier entier ; 409 si le nom y est pris |
| `GET {source}/{nom}/fichier?chemin=` | `{ texte: string }`, un des `fichiers` ; 400 s'il n'est pas du texte |
| `GET {source}/{nom}/versions/{id}` | `{ texte: string }`, le fichier entier |
| `POST {source}/{nom}/versions/{id}/remettre` | `Entiere`, même après un retrait |

`outils` porte des noms nus (`creer_carte`) ; `auteur` et `agent`, des noms à
afficher. Une méthode à relire ne s'écrit ni ne se copie (409) : l'accepter ou
la retirer d'abord. Une erreur est un texte simple à montrer (400, 404, 409). Le serveur annonce
tout changement par `{ "type": "methodes" }` : il faut relire l'état.
