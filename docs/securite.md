# Sécurité (chantier 15)

L'humain décide de ce que les agents peuvent faire. Tout se règle, et le défaut
livré est toujours le choix le plus sûr (principe « tout est réglable, le plus
sûr par défaut » du plan des chantiers). La première partie (15a) apporte :

1. l'héritage des réglages à trois niveaux, application → projet → agent ;
2. les approbations (push, suppression, accès réseau nouveau, flux créé par un
   agent, demandes d'autorisation du harness) ;
3. l'arrêt d'urgence, du projet ou de toute l'application ;
4. les limites de processeur et de mémoire des conteneurs ;
5. le projet archivé.

La deuxième partie (15b) ajoute :

6. le réseau filtré des conteneurs (liste blanche par défaut, liste noire ou
   illimité), par un proxy du moteur ;
7. le coffre à secrets, dans le trousseau du système ;
8. le journal d'audit ;
9. la notification système quand une approbation ou un avis attend l'humain, ou que
   les agents ont fini.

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
| Dossier de travail des agents (`workspace`, `shared` ou `copy`, voir [copies.md](copies.md)) | `shared` | oui | oui |
| Relances d'un harness qui plante (`harnessRestarts`, de 0 à 5, voir [pannes.md](pannes.md)) | 1 | oui | oui |
| Modèles de secours (`modelFallback`, la liste entière) | `[]` | oui | oui |
| Retour au premier modèle (`fallbackReturn`, minutes, 0 : à la demande) | 60 | oui | oui |
| Budget (`budget`, voir [couts.md](couts.md)) | aucun | le sien, en plus | le sien, en plus |
| Mode économie (`economyAt`, en % de l'abonnement, 0 : jamais) | 0 | oui | oui |
| Reprendre seul au renouvellement (`economyResume`) | non | oui | oui |
| Fichier réservé : se libère après (`reserveMinutes`, 0 : jamais, voir [reserves.md](reserves.md)) | 60 | oui | non |
| Conteneurs (`containers`) | `auto` | oui | oui |
| Échanges entre agents avant pause (`relayLimit`) | 8 | oui | non (le compteur est celui du projet) |
| Sous-agents par agent (`subagentLimit`) | 10 | oui | oui |
| Processeurs par conteneur (`cpus`) | `auto` | oui | oui |
| Mémoire par conteneur (`memory`) | `auto` | oui | oui |
| Approbations (`approvals`, une valeur par catégorie) | `ask` pour chaque catégorie | oui, catégorie par catégorie | oui, catégorie par catégorie |
| Options de projet ajoutées par un agent (`projectOptions` : `demander`, `autoriser` ou `refuser`, voir [modeles-de-projet.md](modeles-de-projet.md) § 4) | `demander` | oui | oui |
| Réseau des conteneurs (`network`) | `allowlist` | oui | oui |
| Listes réseau cochées (`networkLists`) | `["fournisseur"]` | oui | oui |
| Domaines autorisés, bloqués (`networkAllow`, `networkBlock`) | `[]` | oui | oui |
| Navigateur des agents (`browser`, voir [navigateur.md](navigateur.md)) | `rules` | oui | oui |
| Contexte max (`contextMax`, jetons) | celui du modèle (Réglages, « Agents et modèles »), sinon celui annoncé par le harness | oui | oui |
| Compacter à (`compactAt`, % du contexte max ; 0 : jamais) | celui du modèle, sinon 80 | oui | oui |
| Secrets (`secrets`, noms seulement, § 7) | aucun | s'ajoutent (et remplacent ceux de même nom) | non (un secret du projet choisit ses agents) |
| Raccourci d'arrêt d'urgence (`emergencyShortcut`) | `Ctrl+Shift+Backspace` | non | non |
| Notifications (§ 9) | éteinte | non (choix du navigateur) | non |
| Délai des observations (`observationDelay`, ms, voir [notifier.md](notifier.md)) | 1000 | oui | oui |
| Versions des fichiers : place en Mo (`codeHistory`, de 0 à 100 000, `0` : ne rien garder, voir [code.md](code.md) § 2) | 300 | oui | non |
| Bus des cartes : événements par seconde et par carte (`busRate`, de 1 à 1000, voir [cartes.md](cartes.md) § 12) | 50 | oui | oui (celui de l'agent créateur pour ses cartes) |
| Voix : transcription (`voiceEngine`) | `binome` | oui | non (le champ du fil sert à tous les agents) |
| Voix : modèle (`voiceModel`) | `auto` | oui | non |
| Voix : langue (`voiceLanguage`) | `auto` | oui | non |
| Voix : envoi automatique (`voiceAutoSend`) | `false` | oui | non |
| Voix : maintenir pour parler (`voiceShortcut`) | `Ctrl+Space` | non | non |
| Dossier des modèles (`modelsDir`) | `null` (`~/Binome/modeles`) | non | non |
| Consigne des agents (`agentGuidance`, 20 000 caractères au plus, voir [conversation.md](conversation.md)) | vide : le texte de Binome | oui | oui |
| Réseau des cartes (`cardNetwork`, voir [cartes.md](cartes.md) § 6) | `ask` (carte par carte) | oui (puis chaque canevas) | non (une carte est celle du projet) |
| Historique du code des cartes (`cardHistory`) | `true` | oui | non |
| Dossier des fichiers déposés (`dropFolder`, relatif au dossier de travail, sans `..` ni dossier caché, voir [cartes.md](cartes.md) § 14) | `deposes` | oui | non |
| Sauvegarde automatique toutes les n heures (`backupEvery`, 0 : jamais, voir [sauvegardes.md](sauvegardes.md)) | 24 | oui | non |
| Fichiers du projet dans les sauvegardes (`backupFiles`) | `true` | oui | non |
| Dossier, durée et exclusions des sauvegardes (`backupDir`, `backupDays`, `backupWeeks`, `backupExclude`) | `~/Binome/sauvegardes`, 7 jours, 4 semaines, `node_modules`, `target`… | non | non |
| Images jointes (`imageMaxMb` en Mo, `imageMaxCount` par message, voir [captures.md](captures.md)) | 5, 8 | oui | non (l'humain joint, à plusieurs agents) |
| Clip de l'écran partagé (`clipSeconds`, `clipFrames`) | 5 s, 4 images | oui | non |
| Versions montrées (`previewFirst`, `previewTests`, `previewPending`, voir [apercu.md](apercu.md) § 6) | montrer d'abord, tests aussitôt, 1 en attente | oui | non |
| Te demander avant de retirer ou changer un test (`testsGuard`, voir [qualite.md](qualite.md) § 1) | oui | oui | non |
| Minutes données à éprouver les tests d'une bonne version (`defectMinutes`, voir [qualite.md](qualite.md) § 4) : du code abîmé tourne, de lui-même en conteneur seulement | 5 | oui | non |
| Flux de travail (`flowLimit`, `flowStepMinutes`, `flowMinutes`, `flowDepth`, `flowHistory`, voir [flux.md](flux.md) § 6) | 3 à la fois, 10 min par étape, 60 min par flux, 3 l'un dans l'autre, 50 exécutions gardées | oui | non |
| Raccourci de capture (`captureShortcut`) | `Ctrl+Alt+C` | non | non |
| Auteur des commits (`gitIdentity`, `{ name, email }`, demandé au premier commit si le Git du PC n'en a pas, voir [code.md](code.md) § 4) | `null` | non | non |
| Connaissances du projet (`knowledge`, `knowledgeModel`, `knowledgeExclude`, voir [connaissances.md](connaissances.md) § 6) | `on`, `auto`, aucun motif | oui | non (un index pour le projet, chacun n'y trouve que ce qu'il peut lire) |
| Citer ses sources, écrire la mémoire du projet (`knowledgeCitations`, `agentMemory`) | `true`, `true` | oui | oui |
| Projet archivé (`archived`) | — | `false` | non |

Les réglages du projet et de l'agent sont rangés **à plat**, à côté des champs
existants (`writeMode` du projet garde sa place : les projets déjà enregistrés
se relisent tels quels ; ce réglage n'est plus proposé : « suggestion » n'a
jamais retenu les écritures des agents, qui restent directes et annulables). `approvals` est un objet `{ catégorie: mode }` dont
une catégorie absente hérite. Un agent qui porte `relayLimit` est refusé à
l'enregistrement (« le réglage relayLimit n'existe pas pour un agent »).

Un changement d'un réglage qui touche la session (conteneurs, processeurs,
mémoire, réseau, secrets) relance la session de l'agent à son prochain message, comme le
réglage « Conteneurs » aujourd'hui.

Interface : dans les Réglages du projet, la rubrique « Comportement »
choisit le niveau (« Projet », ou un agent) et range les réglages par thème.
Chacun montre sa valeur et « Hérité » (l'infobulle dit d'où), ou « Remplacé »
avec un bouton « Hériter ».

## 2. Approbations

Une action sensible d'un agent attend l'accord de l'humain, selon sa catégorie :

| Catégorie (`ApprovalKind`) | Déclencheur aujourd'hui |
| --- | --- |
| `permission` : demande du harness | `session/request_permission` ACP (déjà affichée dans le fil, voir [conversation.md](conversation.md)) |
| `delete` : suppression | l'outil MCP `supprimer_element` |
| `commit` : commit Git | l'outil MCP `commiter` ; la carte montre les fichiers et le message (voir [code.md](code.md) § 4) |
| `push` : push Git | l'outil MCP `pousser` (la carte montre l'adresse, la branche et les commits) et la recette `deployer` |
| `network` : accès réseau nouveau | un domaine refusé par le proxy du réseau filtré (§ 6) |
| `flow` : flux créé par un agent | les outils MCP `creer_flux` et `modifier_flux` : le flux est écrit, mais ne s'exécute pas avant l'accord de l'humain (voir [flux.md](flux.md) § 9) |
| `card` : écriture d'une carte | `binome.canevas.modifier` d'une carte HTML/JS, et `binome.fichiers.ecrire` (un fichier de `fichiersEcrits`, dans un dossier en écriture), au nom de son agent créateur (voir [cartes.md](cartes.md) § 6 et 14) |
| `merge` : travail d'un agent à reprendre | l'outil MCP `rendre_copie` : la demande liste les fichiers que l'agent a changés dans sa copie ; accepté, ils entrent d'un bloc dans le projet (voir [copies.md](copies.md)) |
| `projectOptions` : option d'un modèle de projet | l'outil MCP `appliquer_option` ; la carte montre ce qui s'ajoute. Elle n'est pas dans `approvals` : son réglage `projectOptions` sait aussi refuser (voir [modeles-de-projet.md](modeles-de-projet.md) § 4) |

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

**Outils de Binome** : quand un harness demande l'accord pour un outil MCP de
Binome (`mcp__binome__…`), Binome accepte à la place de l'humain : ces outils
n'agissent que dans le projet et suivent déjà les catégories ci-dessus (une
suppression se demande toujours). Exceptions, où la demande du harness reste :
`lancer_recette` et `arreter_recette`, qui lancent ou arrêtent des programmes ;
`agir_page`, qui peut envoyer un formulaire, sauf quand la page est sur le PC
([navigateur.md](navigateur.md)).
Seul compte le nom d'outil que le harness donne à part (`toolCall.name` ou
`_meta.claudeCode.toolName`), jamais le titre, qui peut être une commande.

**La carte de validation** est la demande d'autorisation existante, avec trois
champs de plus (`Permission` du protocole) :

```ts
type Permission = {
  requestId: string; agentId: string; messageId: string; title: string;
  options: PermissionOption[];
  kind: "permission" | "delete" | "commit" | "push" | "network" | "flow" | "card" | "merge"; // défaut "permission"
  detail?: string; // ce que l'accord engage, sur plusieurs lignes (commit, push)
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
  comprises ; ses recettes et son aperçu aussi, lancés par l'humain ou non ;
- sur la liste des projets, ou avec le bouton « Toute l'application »
  (« Tout » au pied de la barre latérale, là où la place manque) : la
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
  `modifier_element`, `supprimer_element`, `creer_sous_canevas`, `creer_cadre`,
  `modifier_cadre`, `ranger`, `creer_sous_agent`, `tuer_sous_agent`, `observer_element`,
  `ne_plus_observer`, `commiter`, `pousser`, `retenir`, `oublier`…) répondent en erreur « Le projet est
  archivé : il est en lecture seule pour les agents. » ; les outils de lecture
  restent ;
- aucune observation ne se déclenche, et le bouton « Notifier l'agent » ne
  remet rien (voir [notifier.md](notifier.md)) ; après un arrêt d'urgence non
  plus, tant que l'humain n'a pas écrit ;
- tout reste consultable, et l'humain garde la main sur son projet (canevas,
  documents, réglages).

L'interface affiche un bandeau « Projet archivé » au-dessus de la saisie.

## 6. Réseau des conteneurs

Trois modes (`network`), réglables à trois niveaux comme les autres réglages :

| Mode | Effet |
| --- | --- |
| `allowlist` (défaut) : liste blanche | seuls les domaines des listes cochées et les domaines perso autorisés passent |
| `blocklist` : liste noire | tout passe, sauf les domaines des listes cochées et les domaines perso bloqués |
| `unlimited` : illimité | le conteneur partage le réseau du PC (`--network host`), comme avant 15b |

Les listes toutes faites sont un fichier de données,
`crates/binome-store/src/reseau-listes.json` (servi par
`GET /api/network-lists`) :

- **Fournisseur du modèle du harness** (`fournisseur`, coché par défaut) : ses
  domaines dépendent du harness de chaque agent (`api.anthropic.com`… pour
  Claude Code, `api.openai.com`… pour Codex) ;
- dépôts de paquets (npm, PyPI, crates.io, Debian, Arch), forges Git (GitHub,
  GitLab), Hugging Face, registres de conteneurs.

Les réglages sont `networkLists` (identifiants cochés), `networkAllow` et
`networkBlock` (domaines perso) ; chacun hérite ou remplace en entier, une
liste vide comprise. Un domaine couvre ses sous-domaines ; `*.exemple.fr` et
`Exemple.FR.` s'écrivent `exemple.fr` (normalisation par le moteur, qui refuse
en 400 un domaine mal écrit ou une liste inconnue).

**Comment le conteneur sort.** En liste blanche ou noire, le conteneur est
lancé avec `--network none` : il n'a aucune interface réseau, sauf la boucle
locale. Sa seule sortie est le proxy du moteur (`binome-server/src/reseau.rs`,
tokio), joint par des sockets unix :

```
conteneur (--network none)                         PC
  harness ── HTTPS_PROXY=http://127.0.0.1:3128
             │
  binome-relais (127.0.0.1:3128) ── /run/binome/proxy.sock ── proxy du moteur ── Internet
  binome-relais (127.0.0.1:<port du moteur>) ── /run/binome/p<port>.sock ── moteur (pont MCP)
  binome-relais (127.0.0.1:<port local>) ── /run/binome/p<port>.sock ── modèle local (Ollama…)
```

- Chaque session ouvre un dossier temporaire à elle (droits `0700`, dans
  `$XDG_RUNTIME_DIR` ou `/tmp`), monté sur `/run/binome` : `proxy.sock`, et une
  socket par port relayé (le port du moteur pour le pont MCP, ceux des
  serveurs de modèles locaux détectés). Le proxy sait ainsi quel agent parle,
  sans adresse ni jeton.
- `binome-relais`, un petit script Node de l'image, écoute sur
  `127.0.0.1:<port>` pour chaque entrée de `BINOME_RELAIS`
  (`3128=/run/binome/proxy.sock,7070=/run/binome/p7070.sock,…`), relaie
  chaque connexion vers sa socket, puis lance le harness. Les modèles locaux et
  le moteur gardent donc leurs adresses `127.0.0.1:<port>` habituelles.
- Variables posées dans le conteneur : `HTTP_PROXY`, `HTTPS_PROXY` (et en
  minuscules) `= http://127.0.0.1:3128` (le port suivant s'il est relayé),
  `NO_PROXY=localhost,127.0.0.1,::1`, `NODE_USE_ENV_PROXY=1` (le `fetch` de Node,
  22.21 et suivants, suit alors le proxy).
- Le proxy lit `CONNECT hôte:port` (HTTPS) et, dans le tunnel, le SNI du
  `ClientHello` TLS : si le SNI nomme un autre domaine, il doit être permis
  lui aussi. Une requête `http://` en forme absolue est réécrite en forme
  d'origine (`Connection: close`, en-têtes de saut retirés) ; l'en-tête `Host`
  doit correspondre à l'URL. Les adresses de boucle locale et non spécifiées
  (v4 mappées comprises) sont toujours refusées (502) : le PC n'est joignable
  que par les relais.
- Même fonctionnement avec Podman et Docker (sockets unix montées, aucune
  dépendance au réseau du moteur de conteneurs).

**Un domaine refusé** répond `403 Forbidden` avec la raison (« ce domaine
n'est dans aucune liste cochée », « ce domaine est dans la liste noire ») et
propose une carte dans le fil, de catégorie `network` (« Accès réseau refusé :
exemple.fr ») avec « Autoriser ce domaine » et « Laisser bloqué ». La
consigne de l'agent lui dit de réessayer une fois le domaine autorisé. Selon
le mode d'approbation `network` :

| Mode | Effet |
| --- | --- |
| `ask` (défaut) | « Autoriser ce domaine » l'ouvre pour la session de l'agent |
| `first` | l'accord est retenu pour l'agent et le domaine (table `network_grants` du journal) |
| `auto` | un domaine hors liste passe seul ; un domaine **bloqué** reste bloqué et propose sa carte |

Une carte par domaine et par session ; « Laisser bloqué » n'en propose plus
pour cette session. Les cartes réseau survivent à la fin du tour (l'agent peut
réessayer plus tard) et se ferment à l'arrêt de l'agent ou à l'arrêt d'urgence.
Un changement des réglages réseau relance la session au prochain message.

Sur le PC, sans conteneur, rien n'est filtré : l'interface le dit avec le
réglage « Conteneurs ».

## 7. Coffre à secrets

Un secret est une variable d'environnement donnée aux agents (jeton GitHub,
clé d'API…). Rubrique « Secrets » des Réglages (tous les agents de tous les
projets) et des Réglages du projet (tous ses agents, ou certains) :

- **la valeur va dans le trousseau du système** (Secret Service : GNOME
  Keyring, KWallet…, par `keyring-core` et `zbus-secret-service-keyring-store`),
  service `binome`, clé `application/<NOM>` ou `projet/<id>/<NOM>`. Les
  réglages (`reglages.json`, `project.json`) ne gardent que les noms (et les
  agents). Sans trousseau joignable, l'enregistrement échoue avec un message
  clair (500), et un agent qui a des secrets ne démarre pas (« L'agent « X »
  n'a pas pu lire ses secrets : … ») ; il n'y a **pas de repli en clair**.
  `BINOME_TROUSSEAU=memoire` donne un coffre en mémoire (tests, démonstration).
- `GET /api/secrets?project=` rend les noms et `hasValue`, jamais une valeur ;
  `PUT` déclare ou change (une valeur vide garde l'ancienne), `DELETE` retire.
  Un nom est celui d'une variable (`[A-Za-z_][A-Za-z0-9_]*`) ; `PATH`, `HOME`,
  les variables du proxy et `BINOME_*` sont réservées. Une valeur fait au
  moins 4 caractères (plus courte, elle ne pourrait pas être masquée).
- Un secret du projet remplace celui de l'application de même nom ; sans
  valeur à lui, il reprend celle de l'application.
- **Injection** : le conteneur reçoit `-e NOM` (le nom seul ; la valeur est
  dans l'environnement du processus `podman`, jamais dans ses arguments) ; sur
  le PC, dans l'environnement du harness. La consigne de l'agent dit seulement
  « Secrets disponibles en variables d'environnement : A, B. N'écris jamais
  leur valeur. »
- **Masquage** : toute valeur de secret est remplacée par `[secret NOM]` dans
  le fil (en direct, même coupée entre deux morceaux), l'historique, les
  titres d'outils, les demandes d'autorisation et le journal d'audit.
- Un changement de secret relance la session au prochain message.

## 8. Journal d'audit

Table `audit` du `journal.sqlite` du projet : chaque entrée a une date, un
agent, une sorte, une action, un détail et un résultat, secrets masqués.

| Sorte | Ce qui est écrit |
| --- | --- |
| `tool` | chaque appel d'outil MCP de Binome (arguments, « ok » ou l'erreur) |
| `command` | chaque outil ou commande du harness (ACP) : lancé, terminé, échoué |
| `file` | un fichier touché, quand on le sait |
| `network` | chaque domaine autorisé ou refusé (une fois par session et par résultat) |
| `approval` | chaque approbation : demandée, automatique, accordée, refusée, sans réponse |

`GET /api/projects/{id}/audit?agent=&kind=&q=&before=&limit=` lit les plus
récentes d'abord (100 par défaut, 500 au plus ; `q` cherche dans l'action, le
détail et le résultat ; `before` pagine). Dans l'interface, « Journal
d'audit » ouvre une fenêtre filtrable par agent, sorte et texte.

## 9. Notification système

Réglage « Me prévenir quand les agents ont fini ou m'attendent »
(Réglages, rubrique « Appareils »), **éteint par défaut**. L'allumer demande la
permission du navigateur, et seulement à ce moment. Allumé, il ne prévient que
si la page n'est pas sous les yeux de l'humain. L'avis nomme le projet et
l'agent, **jamais la commande ni le contenu** : il peut s'afficher sur un écran
verrouillé. Détails dans [telephone.md](telephone.md).

## Tests

| Niveau | Ce qui est vérifié |
| --- | --- |
| Unitaires (`binome-store`, `heritage`) | héritage à trois niveaux et retour à l'héritage, relecture des anciens réglages, limites, approbations, mémoire des approbations |
| Unitaires (`binome-agents`, `container`) | `--label`, `--cpus`, `--memory`, commandes `ps` et `rm` de l'arrêt |
| Intégration (`binome-server`, `tests/chat/securite.rs`) | chaque mode d'approbation avec le faux harness (permission ACP et suppression), mémoire « première fois », arrêt d'urgence pendant un tour et pendant une construction d'image (faux moteur), arguments des limites, projet archivé |
| Front (`web/src/heritage.ts`, `web/src/securite.ts`) | héritage, sources, raccourci, libellés |
| Navigateur (`e2e/securite.spec.ts`) | arrêt d'urgence pendant un tour ; une approbation de suppression |
| Unitaires (`binome-store`, `reseau`, `coffre`) | normalisation des domaines, verdicts des trois modes, listes par harness, noms et valeurs de secrets, masquage en direct, sources (application, projet, agents), journal d'audit filtré |
| Unitaires (`binome-server`, `reseau`) | le proxy contre des domaines permis et refusés avec un vrai client TCP local : `CONNECT`, SNI, `Host`, forme absolue, boucle locale, en-tête trop long |
| Unitaires et Node (`binome-agents`, `container`, `tests/relais.rs`) | arguments `--network none`, socket montée, variables du proxy, secrets par nom ; le relais `binome-relais` lancé avec Node |
| Intégration (`tests/chat/reseau.rs`, `tests/chat/coffre.rs`) | arguments réseau de chaque mode et héritage avec le faux moteur, carte « Autoriser ce domaine » puis passage, modes `first` et `auto`, « Laisser bloqué », journal d'audit et ses filtres ; un secret jamais présent dans les messages, l'historique, le journal ni aucun fichier écrit, trousseau fermé |
| Front (`web/src/reseau.ts`, `web/src/notifications.ts`) | listes, domaines, secrets, libellés du journal, notifications (permission seulement à l'allumage, page visible) |
| Navigateur (`e2e/reseau.spec.ts`) | « Autoriser ce domaine » puis le journal filtré ; la rubrique Secrets et le masquage dans le fil ; la rubrique Réseau aux trois niveaux |

## Ce qui reste

- La carte de validation vit dans le fil ; sa version « élément du canevas »
  attend les cartes du chantier 4.
- Le déclencheur `flow` viendra avec ses chantiers (9 et 10) ; le modèle, les réglages et la carte sont prêts.
- Réseau : sur le PC, sans conteneur, rien n'est filtré ; Git par SSH ne passe
  pas par le proxy (il faut HTTPS) ; un harness qui ignore `HTTPS_PROXY` ne
  sort pas du tout en mode filtré.
- Journal d'audit : les entrées `file` ne viennent que des outils de Binome ;
  les emplacements (`locations`) des outils ACP ne sont pas encore lus.
- Secrets : les sous-agents ne reçoivent pas les secrets du projet réservés à
  leur agent de base ; les secrets d'un projet mis à la corbeille restent dans
  le trousseau.
- Oublier une approbation mémorisée : pas encore d'interface (la table
  `approvals` du journal se vide à la main).
