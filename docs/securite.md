# Sécurité (chantier 15, première partie)

L'humain décide de ce que les agents peuvent faire. Tout se règle, et le défaut
livré est toujours le choix le plus sûr (principe « tout est réglable, le plus
sûr par défaut » du plan des chantiers). Cette première partie (15a) apporte :

1. l'héritage des réglages à trois niveaux, application → projet → agent ;
2. les approbations (push, suppression, accès réseau nouveau, flux créé par un
   agent, demandes d'autorisation du harness) ;
3. l'arrêt d'urgence, du projet ou de toute l'application ;
4. les limites de processeur et de mémoire des conteneurs ;
5. le projet archivé.

Le réseau filtré des conteneurs, le coffre de secrets et le journal d'audit
viendront ensuite (15b, 15c).

## 1. Héritage des réglages

Un réglage existe à un, deux ou trois niveaux :

| Niveau | Où | Rôle |
| --- | --- | --- |
| Application | `reglages.json` (Réglages) | donne la valeur, toujours définie |
| Projet | `project.json` (Réglages du projet) | la remplace pour ce projet, ou hérite |
| Agent | l'agent dans `project.json` (Réglages du projet, « Réglages de … ») | la remplace pour cet agent, ou hérite du projet |

Règle unique (`binome_store::heritage::herite`, miroir `web/src/heritage.ts`) :
la valeur effective est celle de l'agent s'il la remplace, sinon celle du
projet s'il la remplace, sinon celle de l'application. Une valeur absente (ou
`null`) **hérite** ; « hériter » dans l'interface retire la valeur du niveau.

| Réglage (clé JSON) | Application (défaut) | Projet | Agent |
| --- | --- | --- | --- |
| Mode d'écriture (`writeMode`) | `direct` | oui | oui |
| Conteneurs (`containers`) | `auto` | oui | oui |
| Échanges entre agents avant pause (`relayLimit`) | 8 | oui | non (le compteur est celui du projet) |
| Sous-agents par agent (`subagentLimit`) | 10 | oui | oui |
| Processeurs par conteneur (`cpus`) | `auto` | oui | oui |
| Mémoire par conteneur (`memory`) | `auto` | oui | oui |
| Approbations (`approvals`, une valeur par catégorie) | `ask` pour chaque catégorie | oui, catégorie par catégorie | oui, catégorie par catégorie |
| Raccourci d'arrêt d'urgence (`emergencyShortcut`) | `Ctrl+Shift+Backspace` | non | non |
| Projet archivé (`archived`) | — | `false` | non |

Les réglages du projet et de l'agent sont rangés **à plat**, à côté des champs
existants (`writeMode` du projet garde sa place : les projets déjà enregistrés
se relisent tels quels). `approvals` est un objet `{ catégorie: mode }` dont
une catégorie absente hérite. Un agent qui porte `relayLimit` est refusé à
l'enregistrement (« le réglage relayLimit n'existe pas pour un agent »).

Un changement d'un réglage qui touche la session (conteneurs, processeurs,
mémoire) relance la session de l'agent à son prochain message, comme le
réglage « Conteneurs » aujourd'hui.

Interface : dans les Réglages du projet, la rubrique « Réglages hérités »
choisit le niveau (« Projet », ou un agent) et montre pour chaque réglage sa
valeur et sa source : « hérité de l'application (…) », « hérité du projet
(…) » ou « remplacé », avec un bouton « Hériter » quand il est remplacé.

## 2. Approbations

Une action sensible d'un agent attend l'accord de l'humain, selon sa catégorie :

| Catégorie (`ApprovalKind`) | Déclencheur aujourd'hui |
| --- | --- |
| `permission` : demande du harness | `session/request_permission` ACP (déjà affichée dans le fil, voir [conversation.md](conversation.md)) |
| `delete` : suppression | l'outil MCP `supprimer_element` |
| `push` : push Git | aucun encore (chantier 7) |
| `network` : accès réseau nouveau | aucun encore (15b) |
| `flow` : flux créé par un agent | aucun encore (chantiers 9 et 10) |

`tuer_sous_agent` n'est pas une suppression au sens des approbations : rien ne
se perd (les canaux et les messages restent), et un agent doit pouvoir arrêter
les sous-agents qu'il a lancés sans attendre l'humain.

Chaque catégorie a un mode (`ApprovalMode`), réglable à trois niveaux :

| Mode | Effet |
| --- | --- |
| `ask` (défaut) : demander à chaque fois | une carte de validation attend la réponse |
| `first` : demander la première fois | la première demande d'un agent attend ; une fois accordée, elle est **mémorisée pour ce projet et cet agent** (table `approvals` du `journal.sqlite` du projet) et les suivantes passent seules. Un refus n'est pas mémorisé. |
| `auto` : automatique | rien n'attend |

Une approbation automatique (mode `auto`, ou `first` déjà accordée) répond
au harness, pour `permission`, avec sa première option `allow_once` (sinon
`allow_always`) ; sans option d'accord, la carte s'affiche quand même.

**La carte de validation** est la demande d'autorisation existante, avec deux
champs de plus (`Permission` du protocole) :

```ts
type Permission = {
  requestId: string; agentId: string; messageId: string; title: string;
  options: PermissionOption[];
  kind: "permission" | "delete" | "push" | "network" | "flow"; // défaut "permission"
  remember: boolean; // mode « la première fois » : un accord sera retenu
};
```

Elle s'affiche dans le fil sous le message en cours de l'agent (ou en fin de
fil) avec sa catégorie (« Suppression », « Autorisation du harness »…) et,
avec `remember`, la mention « Ton accord sera retenu pour cet agent ». Une
demande de Binome (suppression) propose « Autoriser » (`allow_once`) et
« Refuser » (`reject_once`). Elle se ferme comme les autres : réponse,
arrêt de l'agent, arrêt d'urgence. Sans réponse en 100 secondes (le pont MCP
abandonne une requête à 120 secondes), elle est retirée et l'outil répond
« L'humain n'a pas répondu à temps. ».

Pendant l'attente, l'agent est « en attente » (`waiting`). Un refus fait
répondre l'outil, en erreur : « L'humain a refusé : {titre}. ».

## 3. Arrêt d'urgence

Un bouton toujours visible, « Arrêt d'urgence », et un raccourci clavier
(réglage `emergencyShortcut`, défaut `Ctrl+Shift+Backspace` : aucun navigateur
ne s'en sert, contrairement à `Shift+Échap` ou `Ctrl+Shift+Échap`, qui ouvrent
un gestionnaire de tâches) arrêtent :

- dans un projet : tous ses agents et sous-agents (tâches interrompues,
  processus tués, messages en cours `cancelled`, demandes d'autorisation
  closes, files vidées) et tous ses conteneurs, constructions d'image
  comprises ;
- sur la liste des projets, ou avec le bouton « Toute l'application » : la
  même chose pour tous les projets ouverts, et tous les conteneurs de Binome.

Les conteneurs sont retrouvés par leur étiquette : chaque conteneur d'agent
est lancé avec `--label fr.binome.projet=<id du projet>` ; l'arrêt lance, avec
chaque moteur détecté, `<moteur> ps -aq --filter label=fr.binome.projet=<id>`
(toute l'application : `label=fr.binome.projet`) puis `<moteur> rm -f <ids…>`.
Une construction d'image en cours est tuée avec la tâche de l'agent.

**Rien ne repart seul** : après l'arrêt, les messages d'agents ne réveillent
plus personne. Le premier message de l'humain relance la conversation
normalement. Un message système le dit : « Arrêt d'urgence : agents,
sous-agents et conteneurs arrêtés. Rien ne repart seul : écris un message pour
relancer. »

Moteur :

- `POST /api/emergency-stop` avec `{ "project": "<id>" }` (le projet) ou `{}`
  (toute l'application) → `{ "agents": n, "containers": n }` (agents qui
  tournaient, conteneurs retirés) ;
- WebSocket : `{ type: "emergencyStop", scope?: "project" | "app" }` (défaut
  `project`).

## 4. Limites des conteneurs

`cpus` et `memory` valent `"auto"`, `"none"` (aucune limite) ou un nombre :

| Réglage | Nombre | `auto` (défaut) | Argument |
| --- | --- | --- | --- |
| `cpus` | cœurs, entier ≥ 1 | la moitié des cœurs du PC, au moins 1 | `--cpus <n>` |
| `memory` | Mo, entier ≥ 64 | 4096 Mo (4 Go) | `--memory <n>m` |

Pourquoi ces défauts : un agent qui lance une compilation parallèle ou une
boucle sans fin garde la moitié du processeur pour l'humain et l'interface ;
4 Go suffisent à Node, au harness et à une compilation courante (cargo, npm),
et un dépassement est arrêté par le moteur de conteneurs dans le conteneur, pas
sur le PC. Avec `none`, l'argument est omis. Sur le PC, sans conteneur, rien
n'est imposable : l'interface le dit.

## 5. Projet archivé

`archived: true` (Réglages du projet, « Archiver le projet » ; désactivé par
défaut) :

- les agents et sous-agents du projet sont arrêtés comme par l'arrêt
  d'urgence (message système « Projet archivé : les agents et sous-agents
  sont arrêtés. »), et plus aucun message ne les réveille ; un message de l'humain
  est gardé et reçoit une seule fois la réponse système « Ce projet est
  archivé : les agents ne travaillent pas. Désarchive-le dans les réglages du
  projet pour les relancer. » ;
- les outils MCP d'écriture (`ecrire`, `ouvrir_canal`, `ajouter_note`,
  `modifier_element`, `supprimer_element`, `creer_sous_canevas`,
  `creer_sous_agent`, `tuer_sous_agent`) répondent en erreur « Le projet est
  archivé : il est en lecture seule pour les agents. » ; les outils de lecture
  restent ;
- tout reste consultable, et l'humain garde la main sur son projet (canevas,
  documents, réglages).

L'interface affiche un bandeau « Projet archivé » au-dessus de la saisie.

## Tests

| Niveau | Ce qui est vérifié |
| --- | --- |
| Unitaires (`binome-store`, `heritage`) | héritage à trois niveaux et retour à l'héritage, relecture des anciens réglages, limites, approbations, mémoire des approbations |
| Unitaires (`binome-agents`, `container`) | `--label`, `--cpus`, `--memory`, commandes `ps` et `rm` de l'arrêt |
| Intégration (`binome-server`, `tests/chat/securite.rs`) | chaque mode d'approbation avec le faux harness (permission ACP et suppression), mémoire « première fois », arrêt d'urgence pendant un tour et pendant une construction d'image (faux moteur), arguments des limites, projet archivé |
| Front (`web/src/heritage.ts`, `web/src/securite.ts`) | héritage, sources, raccourci, libellés |
| Navigateur (`e2e/securite.spec.ts`) | arrêt d'urgence pendant un tour ; une approbation de suppression |

## Ce qui reste

- La carte de validation vit dans le fil ; sa version « élément du canevas »
  attend les cartes du chantier 4.
- Les déclencheurs `push`, `network` et `flow` viendront avec leurs chantiers
  (7, 15b, 9 et 10) ; le modèle, les réglages et la carte sont prêts.
- Oublier une approbation mémorisée : pas encore d'interface (la table
  `approvals` du journal se vide à la main).
