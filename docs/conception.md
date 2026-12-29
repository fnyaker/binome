# Binome : architecture et conception

16 décembre 2026. Version vivante : document de conception du projet Binome (les schémas d'architecture et de feuille de route y sont dessinés).

## Résumé

Binome est une application locale : un binaire Rust unique qui sert une interface web sur `127.0.0.1` et ouvre le navigateur. Un humain et un LLM y travaillent ensemble, en temps réel, sur le même espace de projet.

- **Un projet** ressemble à un projet Claude : des sections, des documents, des données. Sa vue principale est un **canevas infini**, qui peut contenir des **sous-canevas** imbriqués.
- **Humain et LLM sont deux acteurs égaux** sur un même document partagé (CRDT). Chaque modification est attribuée, visible en direct et annulable.
- **Le LLM construit des éléments HTML/JS interactifs** dans le canevas. Ils tournent dans des iframes isolées et n'accèdent aux données qu'à travers un pont contrôlé par le moteur Rust.
- **La recherche fixe le rôle de l'humain** : juge actif, pas lecteur passif. Le canevas offre donc des éléments natifs pour prédire, débattre, décomposer une affirmation, afficher l'incertitude et tracer les décisions.

Choix techniques proposés : Rust (tokio + axum) pour le moteur, [Loro](https://github.com/loro-dev/loro) pour la synchronisation CRDT, SQLite et DuckDB pour le stockage et les données, TypeScript pour l'interface, et une connexion automatique aux agents déjà installés sur le PC (Claude Code, Codex, opencode, Qwen Code…) par le protocole ACP, qui reçoivent les outils du canevas par un serveur MCP intégré.

## Ce que la recherche impose au design

Le rapport de recherche du projet (« Piloter une recherche menée par un LLM sans être expert ») conclut qu'un duo humain+IA laissé à un simple chat fait en moyenne moins bien que le meilleur des deux seuls (g = −0,23 sur 106 études). L'interface doit donc garder l'humain en position de juge actif. Chaque principe ci-dessous devient une fonction concrète de Binome.

| Principe tiré de la recherche | Fonction dans Binome | Jalon |
| --- | --- | --- |
| Débat entre deux agents : juges non experts de 60 % à 88 % de bonnes réponses | Élément « Débat » : deux agents défendent des positions opposées, l'humain tranche, le verdict est journalisé | M3 |
| Prédire avant l'explication (g = 0,36) | Élément « Prédiction » : l'humain répond (curseur, choix) avant que le LLM révèle l'explication | M4 |
| Incertitude calibrée, contradictions explicites | Chaque affirmation porte une jauge de confiance et ses sources ; carte des contradictions entre sources | M3 |
| La chaîne de raisonnement n'est pas fidèle (25 à 39 %) | Le raisonnement s'affiche comme « brouillon » ; la preuve vient de code exécuté, de données et de citations | M2 |
| Décomposer l'évaluation (sandwiching) | Élément « Affirmation » dépliable en sous-affirmations vérifiables | M3 |
| Questions socratiques posées par le LLM | Mode par défaut de l'agent : il pose des questions de cadrage au lieu de conclure seul | M1 |
| Idéation humaine d'abord, contre l'homogénéisation (g = −0,86 en diversité) | Avant une génération d'idées, l'humain note ses pistes ; le canevas montre l'écart avec celles du LLM | M4 |
| Points de décision et initiative mixte (Horvitz) | L'agent s'arrête sur les bifurcations coûteuses et pose une carte de décision dans le canevas | M1 |
| Simulations manipulables (Bret Victor, Distill) | Widgets HTML/JS générés par le LLM avec paramètres réglables | M2 |
| Compréhension mesurée, pas ressentie | Micro-quiz espacés sur les concepts du projet, tableau de maîtrise | M4 |
| Journal de décisions et de responsabilité | Chaque opération est signée par son acteur (humain ou agent) et rejouable | M0 |

La recherche prévient aussi que ces résultats sont fragiles (petits échantillons, préprints). Binome doit donc pouvoir mesurer ses propres effets : le journal des décisions sert aussi de donnée d'évaluation.

## Concepts du produit

Un projet contient des sections, des documents, des jeux de données et un arbre de canevas. Tout ce qui est visible dans un canevas est un **élément** typé, créé indifféremment par l'humain ou par le LLM.

| Objet | Rôle | Contenu |
| --- | --- | --- |
| Projet | Un sujet de recherche ou de travail | Instructions du projet, membres (humain, agents), réglages du modèle |
| Section | Regroupement dans la barre latérale | Documents, jeux de données, canevas |
| Document | Texte riche collaboratif (Markdown) | Édité en direct par les deux acteurs, citable dans le canevas |
| Jeu de données | Table locale ou connexion externe | Table DuckDB, fichier CSV/Parquet, ou base externe (Postgres, SQLite) |
| Canevas | Surface infinie (pan, zoom) | Éléments positionnés, liens entre éléments, cadres |
| Sous-canevas | Canevas enfant | Apparaît dans son parent comme une tuile-portail ; on y entre par zoom ou double-clic |

**Types d'éléments du canevas**

- **Note** : texte court, Markdown.
- **Document intégré** : vue vivante d'un document du projet.
- **Widget** : HTML/JS/CSS libre, écrit par le LLM ou l'humain, connecté aux données (section suivante).
- **Vue de données** : table ou graphique branché sur une requête, sans code.
- **Affirmation** : une proposition, sa confiance, ses sources et ses sous-affirmations.
- **Hypothèse** et **arbre de recherche** : questions, pistes et statut (en cours, étayé, réfuté, incertain).
- **Décision** : options, coûts, risques, et le choix de l'humain une fois tranché.
- **Débat** : deux colonnes d'arguments, sources, verdict.
- **Prédiction** et **Quiz** : la couche « comprendre ».
- **Portail** : l'entrée d'un sous-canevas.
- **Lien** : une arête typée entre deux éléments (soutient, contredit, dépend de, détaille).

Les éléments natifs (affirmation, débat, décision…) sont eux-mêmes implémentés comme des widgets de référence. Le LLM peut donc s'en inspirer, les dériver ou en créer de nouveaux types pour un projet donné.

## Architecture technique

Un seul processus Rust fait tout : serveur HTTP et WebSocket, état des projets, agents LLM, accès aux données. Le navigateur n'est qu'une vue ; l'état de référence vit dans le moteur et sur le disque.

```text
Navigateur                         Moteur Rust (binaire unique)          Hors du moteur
┌──────────────────────┐   WS     ┌──────────────────────────────┐
│ Interface TypeScript │◄────────►│ binome-server  HTTP, WS, UI  │
│ (Loro en WASM)       │          │ binome-core    document Loro │
├──────────────────────┤          │ binome-agents  découverte,   │◄──► agents du PC (ACP) :
│ Widgets HTML/JS      │◄────────►│                client ACP    │     Claude Code, Codex, opencode…
│ (iframes isolées)    │          │ binome-data    DuckDB, droits│◄──► bases externes, modèles locaux
└──────────────────────┘          │ binome-store   SQLite, disque│◄──► ~/Binome/projets/
                                  │ binome-mcp     outils MCP    │───► donnés aux agents
                                  └──────────────────────────────┘
```

Le navigateur et les agents externes passent tous par le moteur ; seul `binome-core` modifie l'état du projet.

**Organisation en crates (workspace Cargo)**

| Crate | Responsabilité | Bibliothèques envisagées |
| --- | --- | --- |
| `binome-core` | Modèle : projets, sections, documents, canevas, éléments, journal d'opérations | `loro`, `serde`, `uuid` |
| `binome-store` | Persistance : un dossier par projet, SQLite pour les métadonnées, instantanés CRDT | `rusqlite` ou `sqlx` |
| `binome-data` | Jeux de données, requêtes, connecteurs externes, contrôle d'accès | `duckdb`, `sqlx` (Postgres) |
| `binome-agent` | Découverte des agents du PC, client ACP, boucle d'agent pour les modèles locaux, débat multi-agents | `tokio::process`, ACP (JSON-RPC), `reqwest` pour les API compatibles OpenAI |
| `binome-mcp` | Serveur MCP exposant les mêmes outils à des agents externes | [`rmcp`](https://docs.rs/crate/rmcp) |
| `binome-server` | HTTP, WebSocket, service des fichiers de l'UI et des widgets | `tokio`, `axum`, `rust-embed` |
| `binome` (binaire) | Lancement, ouverture du navigateur, configuration | `clap`, `keyring` |

**Synchronisation temps réel.** Chaque projet est un document [Loro](https://github.com/loro-dev/loro) (CRDT écrit en Rust, arbres déplaçables, listes, texte riche). Le navigateur charge la même bibliothèque en WebAssembly (`loro-crdt`). Le moteur relaie les mises à jour par WebSocket. Une demande HTTP peut les doubler : l'interface joint donc à chacune ce qu'elle a écrit (`x-binome-ecrits`), et avant d'agir le moteur attend de l'avoir reçu, trois secondes au plus (`crates/binome-server/src/retard.rs`). L'agent LLM écrit directement dans le document côté Rust : pour l'interface, c'est un pair comme un autre, avec son curseur et sa présence. L'historique Loro donne gratuitement l'attribution par acteur, l'annulation par acteur et le retour à une version.

**Stockage sur disque.** `~/Binome/projets/<nom>/` contient `projet.loro` (état CRDT), `meta.sqlite` (index, journal de décisions, conversations), `docs/*.md` (export lisible), `widgets/<id>/` (sources des widgets) et `data/*.duckdb` ou `*.parquet`. Ce dossier reste lisible et versionnable avec Git.

**Interface.** TypeScript avec un framework léger (SolidJS ou Svelte), Vite pour le développement, embarquée dans le binaire en production. Le canevas est fait maison en DOM (transformations CSS pour le pan et le zoom), car chaque widget est une iframe et un canevas en `<canvas>` ne peut pas en contenir. [tldraw](https://tldraw.dev/sdk-features/license-key) a été écarté : il exige une clé de licence et impose son propre modèle de synchronisation. [xyflow](https://xyflow.com) (licence MIT) reste une option pour gagner du temps sur les liens entre éléments.

Une interface écrite en Rust (Leptos, compilé en WebAssembly) est possible, mais la recommandation est TypeScript : les widgets sont du JavaScript, et l'écosystème d'éditeurs (CodeMirror, ProseMirror) y est bien plus riche.

## Éléments interactifs HTML/JS

Un widget est un petit programme HTML/JS que le LLM écrit et réécrit à la demande. Il tourne isolé dans une iframe et ne parle au reste de l'application que par un pont de messages. Le moteur Rust décide de ce qu'il a le droit de lire ou d'écrire.

**Isolation**

- Les widgets sont servis depuis une **origine distincte** (un second port local, par exemple `127.0.0.1:7071`), dans une iframe `sandbox="allow-scripts"` sans `allow-same-origin`. Ils ne voient ni le DOM de l'application, ni ses cookies, ni le jeton de session.
- Une politique CSP stricte bloque le réseau par défaut. Les bibliothèques courantes (D3, Plotly, Three.js, KaTeX) sont servies localement depuis un dossier livré avec Binome, pour fonctionner hors ligne.
- Un widget qui plante ou boucle n'affecte que sa tuile : l'interface peut le recharger ou le geler.

**Le pont `binome`** (petite bibliothèque injectée dans chaque widget)

| Fonction | Rôle |
| --- | --- |
| `binome.data.query(sql, params)` | Lire un jeu de données autorisé ; renvoie des lignes |
| `binome.data.subscribe(sql, cb)` | Recevoir les nouvelles lignes quand les données changent |
| `binome.data.write(table, rows)` | Écrire, seulement si le widget a ce droit |
| `binome.state.get/set(key)` | État partagé du widget, synchronisé (CRDT) entre humain et LLM |
| `binome.emit(event, payload)` | Signaler une action (choix, réponse de quiz, sélection) au LLM et aux autres éléments |
| `binome.on(event, cb)` | Réagir aux événements d'autres éléments ou de l'agent |
| `binome.ask(question)` | Poser une question à l'agent depuis le widget |

**Droits d'accès.** Chaque widget a un manifeste : jeux de données lisibles, tables modifiables, événements écoutés. Le LLM le propose en créant le widget. Toute écriture dans une base externe, ou tout accès réseau, demande une validation de l'humain la première fois.

**Données.** DuckDB sert de moteur d'analyse local : il lit CSV, Parquet et JSON, et peut attacher des bases SQLite ou Postgres. Le LLM crée des tables, importe des fichiers et écrit des requêtes ; les widgets n'en voient que le résultat. Les bases externes passent par des connecteurs déclarés dans le projet, en lecture seule par défaut.

**Boucle de travail.** Le LLM écrit le widget, le moteur le charge, et les erreurs de console du widget remontent à l'agent. Il peut ainsi corriger son code sans que l'humain ait à copier une erreur. L'humain peut ouvrir le code dans un éditeur intégré et le modifier lui-même.

## Le LLM comme collaborateur

L'agent travaille dans le canevas, pas dans une bulle de chat à côté. Il lit l'état du projet, agit par des outils typés, et chacune de ses actions apparaît en direct, attribuée et annulable.

**Outils donnés à l'agent**

| Famille | Outils |
| --- | --- |
| Canevas | lire le canevas visible, créer, déplacer, modifier ou supprimer un élément, relier deux éléments, créer un sous-canevas |
| Widgets | écrire ou modifier le code d'un widget, lire ses erreurs de console, lire ses événements |
| Documents | lire, créer, modifier un document (éditions ciblées, pas de réécriture complète) |
| Données | lister les jeux de données, exécuter une requête, créer une table, importer un fichier |
| Recherche | recherche web, lecture de page, exécution de code dans un bac à sable |
| Collaboration | poser une carte de décision, poser une question de prédiction, lancer un débat, demander l'avis de l'humain |

**Conscience de l'humain.** L'agent reçoit un flux d'événements : ce que l'humain regarde (zone du canevas, élément sélectionné), ce qu'il vient de modifier, ses réponses aux widgets. Il peut donc réagir à une action plutôt qu'à un message. L'humain voit en retour où travaille l'agent (curseur, élément en cours d'édition) et peut l'interrompre à tout moment.

**Plusieurs agents.** Un projet peut lancer plusieurs agents aux rôles distincts : chercheur, avocat du diable, tuteur, ou les deux débatteurs. Chacun est un acteur avec son nom et sa couleur.

**Agents du PC, détectés automatiquement.** Binome ne réinvente pas l'agent : il se branche sur ceux déjà installés et connectés à leurs comptes. Au lancement, le moteur cherche leurs commandes dans le `PATH` et les pilote par le protocole [ACP](https://agentclientprotocol.com) (Agent Client Protocol : JSON-RPC sur l'entrée et la sortie standard), le standard que Zed, JetBrains et d'autres éditeurs utilisent déjà. Binome joue le rôle de l'éditeur.

| Agent | Commande détectée | Lancement en mode ACP |
| --- | --- | --- |
| Claude Code | `claude` | adaptateur `npx @agentclientprotocol/claude-agent-acp` (utilise la connexion Claude Code existante) |
| Codex | `codex` | adaptateur `npx @agentclientprotocol/codex-acp` |
| pi | `pi` | adaptateur `npx -y pi-acp` (demande Node.js ; le chemin de `pi` détecté est transmis dans `PI_ACP_PI_COMMAND`) |
| opencode | `opencode` | `opencode acp` |
| Qwen Code | `qwen` | `qwen --acp` |
| Antigravity | `agy` | `agy acp --process-per-session` |
| GitHub Copilot, Cursor, Goose, Kimi, Kilo, Devin, Grok | `copilot`, `cursor-agent`, `goose`, `kimi`, `kilo`, `devin`, `grok` | sous-commande ou option `acp` propre à chacun |
| Gemini CLI | `gemini` | `gemini --acp` (clé d'API payante ou licence d'entreprise : Google l'a coupé pour les comptes personnels le 18 juin 2026) |

**Modèles locaux.** Le moteur sonde aussi les serveurs compatibles OpenAI sur la machine : l'IA locale d'Omarchy (`127.0.0.1:11435`, clé lue dans `~/.config/omarchy/agent-local/key`), Ollama (`11434`), LM Studio (`1234`) et llama.cpp (`8080`). Ces modèles n'ont pas d'outils propres : Binome les fait tourner dans sa propre boucle d'agent. Une clé d'API directe (Anthropic ou autre) reste possible, mais n'est plus nécessaire pour commencer.

**Le contexte.** Pour chaque session, le moteur fournit à l'agent les instructions du projet, un résumé du canevas courant, les éléments sélectionnés et les derniers événements de l'humain.

**Serveur MCP intégré.** Les outils du canevas sont exposés en MCP, avec le SDK Rust officiel [`rmcp`](https://docs.rs/crate/rmcp). À l'ouverture d'une session ACP, Binome passe ce serveur à l'agent (`mcpServers`) : Claude Code, Codex ou opencode reçoivent alors les outils du canevas en plus des leurs. Le même serveur reste ouvert à tout client MCP, comme Claude Desktop.

## Sécurité et confidentialité

Le principal risque est un widget ou un agent qui ferait plus que prévu sur la machine. Les règles suivantes le contiennent.

- Le serveur n'écoute que sur `127.0.0.1`. Un jeton aléatoire, généré au lancement et passé dans l'URL ouverte, protège l'API et le WebSocket contre les autres sites ouverts dans le navigateur. Les en-têtes `Origin` et `Host` sont vérifiés.
- Les widgets n'ont ni accès réseau, ni accès disque, ni accès au jeton : tout passe par le pont, filtré par leur manifeste.
- Les clés d'API sont rangées dans le trousseau du système (`keyring`), jamais dans le dossier du projet.
- L'exécution de code par l'agent se fait dans un sous-processus isolé, avec un dossier de travail limité au projet et un délai maximal.
- Les actions irréversibles (écriture dans une base externe, suppression d'un jeu de données, appel réseau d'un widget) passent par une carte de validation humaine.
- Rien ne quitte la machine sauf les appels au fournisseur LLM choisi. Avec un modèle local, rien ne sort du tout.

## Feuille de route

Six jalons, chacun livrable et utilisable. Dès M1, Binome doit servir sur un vrai sujet : la recherche recommande de construire un outil de pensée en l'utilisant.

| Jalon | Contenu | Critère de sortie |
| --- | --- | --- |
| M0 · Socle | Serveur axum, projets, sections, documents, canevas de notes ; synchronisation Loro par WebSocket, journal des opérations | Deux onglets éditent le même canevas en direct |
| M1 · Agents du PC dans le canevas | Détection auto des agents et modèles locaux, sessions ACP ; outils du canevas par MCP, cartes de décision, présence | Claude Code ou opencode bâtit un canevas sur un vrai sujet |
| M2 · Widgets et données | Iframes isolées, pont `binome`, manifestes de droits ; DuckDB, import CSV et Parquet, erreurs remontées à l'agent | Le LLM crée un widget branché sur une table et corrige ses erreurs |
| M3 · Couche « vérifier » | Sous-canevas, affirmations décomposables, liens typés ; débat entre deux agents, jauges de confiance, contradictions | Un débat tranché par l'humain est enregistré au journal |
| M4 · Couche « comprendre » | Questions de prédiction, quiz espacés, tableau de maîtrise ; idéation humaine d'abord, guidage adaptatif | La compréhension d'un concept est mesurée par quiz espacés |
| M5 · Ouverture | Connecteurs Postgres, export du projet ; option Tauri, plusieurs humains en réseau local | Un second humain rejoint le projet depuis le réseau local |

Chaque jalon se termine quand son critère de sortie est démontré dans l'application, pas seulement par des tests. L'ordre M3 puis M4 peut s'inverser si tu veux d'abord la couche d'apprentissage.

## Questions ouvertes

Ces points changent le périmètre ; une réponse par défaut est proposée pour chacun.

- [ ] **Dépôt** : créer un dépôt GitHub privé `binome` pour le code ? Par défaut : oui, dès le jalon M0.
- [ ] **Fournisseur LLM** : tranché le 16 décembre : les agents installés sur le PC d'abord (détectés et pilotés par ACP), puis les serveurs de modèles locaux ; une clé d'API directe reste en option.
- [ ] **Utilisateurs** : une seule personne par instance, ou plusieurs humains sur le même projet (réseau local) ? Par défaut : une personne, mais le CRDT laisse la porte ouverte.
- [ ] **Framework d'interface** : SolidJS, Svelte ou React ? Par défaut : SolidJS (réactif, léger, proche de la logique des signaux CRDT).
- [ ] **Interface en Rust** : faut-il aussi écrire l'interface en Rust (Leptos) ? Par défaut : non, TypeScript pour l'interface, Rust pour tout le moteur.
- [ ] **Application de bureau** : rester sur le navigateur, ou envelopper plus tard dans Tauri ? Par défaut : navigateur, Tauri en option après M5.
- [ ] **Premier projet réel** : sur quel sujet tester Binome dès M1 ? La recherche recommande de construire l'outil en l'utilisant sur un vrai problème.
