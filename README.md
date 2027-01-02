# Binome

Binome est une application locale où un humain et des LLM travaillent ensemble, en temps réel, sur des tâches complexes. Chaque projet a des sections, des documents et un canevas infini avec des sous-canevas. Humain et LLM y sont deux acteurs égaux : chaque modification est synchronisée en direct, attribuée et annulable.

Le moteur est écrit en Rust et sert une interface web sur `127.0.0.1`. Le document de conception complet (principes tirés de la recherche, architecture, feuille de route) est dans [docs/conception.md](docs/conception.md).

## Lancer

Prérequis : Rust 1.89 ou plus récent, Node.js 20.19 ou 22.12 et plus récent, et de quoi compiler le moteur de dictée (cmake, un compilateur C++ et libclang).

```sh
cd web && npm install && npm run build && cd ..
cargo run --release -p binome
```

Le moteur affiche une adresse du type `http://127.0.0.1:7070/#token=…` et ouvre le navigateur. Les projets sont rangés dans `~/Binome/projets/` (modifiable avec `--data`).

Options utiles : `--port 7070`, `--port-cartes 7071` (l'origine des cartes HTML/JS, voir [docs/cartes.md](docs/cartes.md) ; par défaut le port + 1), `--data <dossier>`, `--no-open`, `--token <jeton>`, `--no-agents`.

## Agents du PC

Vocabulaire : un **harness** est le programme installé sur le PC qui fait tourner une IA (Claude Code, pi, Qwen Code, Codex…) ; un **agent** est un participant IA d'un projet, avec un nom, un harness, un modèle et un effort. Un harness peut fournir plusieurs agents, et un projet peut réunir des agents de plusieurs harness.

Au lancement, Binome cherche les harness installés et s'y connecte par le protocole [ACP](https://agentclientprotocol.com) (Agent Client Protocol). Il ne demande aucune clé d'API : chaque harness garde sa propre connexion. Ceux qui manquent s'installent depuis les Réglages, où l'on s'y connecte aussi, même sur un serveur sans écran (voir [docs/harness-serveur.md](docs/harness-serveur.md)).

| Agent | Commande cherchée | Lancement ACP |
| --- | --- | --- |
| Claude Code | `claude` | `npx -y @agentclientprotocol/claude-agent-acp` (demande Node.js) |
| Codex | `codex` | `npx -y @agentclientprotocol/codex-acp` (demande Node.js) |
| pi | `pi` | `npx -y pi-acp` (demande Node.js ; transmet le chemin de pi dans `PI_ACP_PI_COMMAND`) |
| opencode | `opencode` | `opencode acp` |
| Qwen Code | `qwen` | `qwen --acp` |
| Antigravity | `agy` | `agy acp --process-per-session` |
| Copilot, Cursor, goose, Kimi, Kilo, Devin, Grok | `copilot`, `cursor-agent`, `goose`, `kimi`, `kilo`, `devin`, `grok` | option ACP propre à chacun |
| Gemini CLI | `gemini` | `gemini --acp` ; ne marche plus avec un compte Google personnel depuis le 18 juin 2026 : prendre Antigravity, ou une clé d'API payante |

Il sonde aussi les serveurs de modèles locaux compatibles OpenAI : l'IA locale d'Omarchy (`127.0.0.1:11435`, clé lue dans `~/.config/omarchy/agent-local/key`), Ollama (`11434`), LM Studio (`1234`) et llama.cpp (`8080`). L'état s'affiche sur la page d'accueil et dans la barre latérale ; `GET /api/harnesses` donne le détail.

Binome vérifie que chaque harness répond (poignée de main `initialize`), puis le lance à la demande, un processus par agent, pour la conversation du projet (voir [docs/conversation.md](docs/conversation.md)).

### Dans des conteneurs

Par défaut, chaque agent tourne dans un conteneur Podman (ou Docker, si Podman manque) où il est root : il peut installer des paquets et lancer des commandes, et le seul dossier du PC qu'il voit est le dossier de travail de son projet, ou celui de son fil, monté sur `/projet`. Les comptes, réglages et modèles du harness suivent par une copie de sa configuration, sans que celle du PC soit jamais montée. Le choix se fait dans les Réglages (« Conteneurs » : automatique, Podman, Docker, ou « Sur le PC, sans conteneur » pour l'ancien comportement). Le premier lancement construit l'image du harness, ce qui prend quelques minutes. Voir [docs/conteneurs.md](docs/conteneurs.md). Claude Code, Codex, pi, opencode, Qwen Code, Antigravity et Gemini CLI savent tourner en conteneur ; les autres harness se lancent « Sur le PC ».

### Recettes et aperçu

Un projet nomme ses commandes dans `.binome/recettes.json` (`tester`, `montrer`…), que Binome propose d'après ses fichiers. L'application servie par `montrer` se voit dans une carte Aperçu, en taille d'ordinateur, de tablette ou de téléphone, et suit chaque changement ; les agents la voient aussi, et reçoivent des sorties courtes. Une application à fenêtre s'y utilise de la même façon, et les services d'un fichier Compose (base, API, site) se lancent après vérification (voir [docs/services.md](docs/services.md)). Une carte Qualité garde l'histoire des tests, et un test retiré ou affaibli attend ton accord. Voir [docs/apercu.md](docs/apercu.md) et [docs/qualite.md](docs/qualite.md).

Un agent peut ouvrir un vrai navigateur, pour essayer un site ou s'en servir. Tu le vois en direct dans une carte Navigateur, tu peux prendre la main (par exemple pour te connecter) puis la rendre. Un site nouveau se demande, le profil est jetable et tout son réseau passe par Binome. Voir [docs/navigateur.md](docs/navigateur.md).

### Images

Une carte Image crée et retouche les images du projet : par des outils exacts et des scripts, sans rien d'inventé, ou par un modèle d'images de ton choix, sur ce PC ou en ligne, qui peut ne changer qu'une zone. Voir [docs/images.md](docs/images.md).

### Flux de travail

Un flux enchaîne des étapes : un agent écrit, un autre relit, un script teste, une condition choisit la suite, tu valides. Le bouton « Flux » du canevas en crée un, à partir de zéro ou d'un modèle ; il se dessine à la souris, se lance d'un clic, par `/nom` ou tout seul (à une heure, à la fin d'une réponse, quand un fichier change), et se suit en direct. Un flux écrit par un agent attend ton accord. Voir [docs/flux.md](docs/flux.md).

### Sur téléphone

La même interface s'adapte à un petit écran (le fil, les cartes une par une, le canevas au doigt), garde une taille de texte par appareil et s'installe sur l'écran d'accueil. Voir [docs/telephone.md](docs/telephone.md). Il peut être prévenu Binome fermé, par une notification chiffrée : [docs/sonner.md](docs/sonner.md).

Un téléphone rejoint le PC en HTTPS, par Tailscale ou sur le réseau local avec un certificat. C'est fermé par défaut ; chaque appareil s'associe avec un QR à usage unique et se retire d'un clic. Le tien peut tout faire comme le PC ; sur un serveur sans écran, `binome associer` donne ce QR dans le terminal. Voir [docs/acces-distant.md](docs/acces-distant.md).

Binome s'installe aussi sur un serveur Linux toujours allumé, avec son propre compte et ses secrets chiffrés, en une commande, ou avec Docker Compose ([docs/compose.md](docs/compose.md)). Voir [docs/installation-serveur.md](docs/installation-serveur.md).

Un autre PC se relie à Binome avec une commande donnée dans Réglages, « Machines ». Un agent peut y travailler, dans une copie du dossier du projet que Binome tient à jour. Voir [docs/connecteur.md](docs/connecteur.md) et [docs/conteneurs-distants.md](docs/conteneurs-distants.md). « J'éteins ce PC » lui fait rendre son travail avant de l'éteindre : [docs/eteindre.md](docs/eteindre.md).

Une machine Linux à part devient un **worker** avec une seule commande, copiée au même endroit : elle s'installe, démarre seule et sert tous les projets. Voir [docs/workers.md](docs/workers.md).

## Développer

```sh
# Terminal 1 : le moteur, avec un jeton fixe
cargo run -p binome -- --no-open --token dev

# Terminal 2 : l'interface avec rechargement à chaud sur http://localhost:5173/#token=dev
cd web && npm run dev
```

En mode debug, le moteur relit `web/dist` à chaque requête : un `npm run build` suffit pour voir l'interface à jour sans recompiler Rust.

## Tests

**Règle du dépôt : on écrit toujours les tests avant le code.** Un changement commence par un test qui échoue, puis le code qui le fait passer. Une PR n'est fusionnée que si toute la CI est verte, tests par mutation compris.

| Niveau | Commande | Ce qui est vérifié |
| --- | --- | --- |
| Unitaires Rust | `cargo test` | Schéma, protocole, stockage, sécurité, détection des harness, sessions ACP, proxy du réseau filtré contre un vrai client TCP local |
| Intégration Rust | `cargo test -p binome-server --test sync` | Le vrai serveur, deux clients WebSocket qui éditent le même canevas, jeton et origine |
| Conversation Rust | `cargo test -p binome-agents --test session` et `cargo test -p binome-server --test chat` | Sessions ACP et conversation de bout en bout contre `binome-faux-harness` (dont l'usage, le compactage par `/compact` ou par session neuve et les commandes du fil, voir [docs/contexte.md](docs/contexte.md)), un faux harness de test (jamais un vrai), et un faux `podman` (ou `docker`) en script shell pour le chemin conteneur, qui vérifie les montages (jamais un vrai moteur) ; le pont Node `binome-mcp.js` y est lancé pour de vrai (test ignoré si `node` manque) |
| Voix Rust | `cargo test -p binome-voix` et `cargo test -p binome-server --test voix` | Détection des outils de dictée (PATH et HOME simulés), gestionnaire de modèles contre un faux serveur HTTP local (progression, reprise, empreinte, annulation), découpage et rééchantillonnage, faux moteur de transcription |
| Transcription réelle (lente) | `cargo test --release -p binome-voix --test lent -- --ignored` | Whisper tiny et Silero VAD sur un WAV court, Supertonic réécouté par Whisper small, Parakeet si ONNX Runtime ≥ 1.24 est là : télécharge les modèles (jamais en CI) dans `target/modeles-test` ou `BINOME_MODELES_TEST` |
| Captures | `cargo test -p binome --test capture`, `cargo test -p binome-server --test chat images`, `web/e2e/captures.spec.ts` | `binome capture` contre le vrai moteur avec un faux outil, images reçues par un faux harness qui les lit et par un autre, partage d'écran simulé, flou, clip (voir [docs/captures.md](docs/captures.md)) |
| Recettes et aperçu | `cargo test -p binome-server --test chat recettes`, `web/e2e/apercu.spec.ts` | Une vraie petite application Node, lancée, relayée, relancée quand ses fichiers changent, dans une carte et dans le Chromium de `capturer_apercu` ; une version montrée, ses tests derrière sur une copie figée, coupés par un rejet (`--test chat epreuves`) (voir [docs/apercu.md](docs/apercu.md)) |
| Fenêtres et services | `cargo test -p binome-core compose`, `cargo test -p binome-agents --test ecran`, `cargo test -p binome-server --test chat graphique`, `web/e2e/graphique.spec.ts` | Une fenêtre vue et pilotée dans la carte (faux serveur VNC), un fichier Compose accepté ou refusé, l'état, les journaux et les données d'essai (faux `podman compose`) (voir [docs/services.md](docs/services.md)) |
| Qualité des tests | `cargo test -p binome-core`, `cargo test -p binome-server --test chat epreuves`, `web/e2e/apercu.spec.ts` | Un petit projet d'exemple avec cinq bugs connus : des tests faibles en laissent passer quatre, qui sont signalés, des tests forts aucun (voir [docs/qualite.md](docs/qualite.md)) |
| Fichiers et versions | `cargo test -p binome-server code::`, `cargo test -p binome-store versions` | Mesures, retours, fusions, propositions, liens symboliques, puis les tours du faux harness de bout en bout (voir [docs/code.md](docs/code.md)) |
| Carte Fichier | `cargo test -p binome-server documents::`, `cargo test -p binome-server --test chat fichier::` | Plages d'octets, remplacement, classeurs piégés, pages isolées, annotations, puis les documents convertis par un faux LibreOffice, sur le PC et dans un faux conteneur (voir [docs/fichier.md](docs/fichier.md)) |
| Carte Image | `cargo test -p binome-images`, `cargo test -p binome-server --test chat images_retouche`, `web/src/image.test.ts`, `web/e2e/image.spec.ts` | Chaque retouche au pixel, la zone rendue par un modèle recollée sans rien changer autour, de faux services OpenAI et Gemini, scripts dans un faux conteneur, accords, arrêt, puis la carte à la souris et au doigt (voir [docs/images.md](docs/images.md)) |
| Connaissances | `cargo test -p binome-connaissances`, `cargo test -p binome-server --test chat connaissances::` | Découpage, index, recherche, puis de bout en bout : ce qui se trouve, ce qu'un agent ne doit pas trouver, PDF piégé, coffre masqué, mémoire, avec un faux modèle de sens (voir [docs/connaissances.md](docs/connaissances.md)) |
| Conversations importées | `cargo test -p binome-core historique`, `cargo test -p binome-store historique`, `cargo test -p binome-server historique`, `web/src/historique.test.ts`, `web/e2e/historique.spec.ts` | Archives de ChatGPT et de Claude : formats, branches, fichiers piégés ou trop gros, réimport sans double, recherche, accès des agents, puis l'écran (voir [docs/historique.md](docs/historique.md)) |
| Méthodes | `cargo test -p binome-server methodes`, `cargo test -p binome-connaissances classement`, `web/src/methodes.test.ts`, `web/e2e/methodes.spec.ts` | Dossiers, liens et tailles refusés, versions, ce qu'un agent en reçoit et quand, accords, méthode venue d'ailleurs à relire, puis la carte sur ordinateur et téléphone (voir [docs/methodes.md](docs/methodes.md)) |
| Recherche sur le web | `cargo test -p binome-server --test chat recherche`, `cargo test -p binome-server web::`, `web/src/recherche.test.ts`, `web/e2e/recherche.spec.ts` | Le flux livré de bout en bout, une piste ou un recoupement perdus, le rôle prêté à une copie, ce que l'accord pour une recherche ouvre et ce qu'il laisse fermé, puis la carte sur ordinateur et téléphone (voir [docs/recherche.md](docs/recherche.md)) |
| Remonter le fil | `cargo test -p binome-store fil::`, `cargo test -p binome-server --test chat fil::`, `web/src/remonter.test.ts`, `web/e2e/remonter.spec.ts` | Pages autour, avant et après un message, trous comblés sans doublon, lecture qui ne bouge pas, message disparu, téléphone (voir [docs/conversation.md](docs/conversation.md)) |
| Raccourcis réglables | `cargo test -p binome-store shortcuts`, `web/src/touches.test.ts`, `web/src/raccourcis.test.ts`, `web/e2e/raccourcis.spec.ts` | Touches lues sur tout clavier, conflits et refus dits, usage aussitôt sur le canevas, dans une carte et dans l'aide, retour à l'origine, téléphone |
| Croquis | `cargo test -p binome-core croquis`, `cargo test -p binome-server --test chat croquis::`, `web/e2e/croquis.spec.ts` | Formes vérifiées, dessin et effacement par un agent, feuille en mots, puis dessiner à la souris, au stylet, au doigt, au clavier et à deux onglets, et envoyer à un agent (voir [docs/reperes.md](docs/reperes.md) § 6) |
| Diagnostics du code | `cargo test -p binome-server langages`, `web/e2e/langages.spec.ts` | Le dialogue avec un serveur de langage, son arrêt et sa mémoire, le réglage, l'outil des agents, avec un faux serveur (voir [docs/code.md](docs/code.md) § 6) |
| Demandes de fusion GitHub | `cargo test -p binome-server github`, `cargo test -p binome-server --test chat github`, `web/src/github.test.ts`, `web/e2e/github.spec.ts` | Relier, ouvrir, relire ligne à ligne, lire les tests et leur journal, faire corriger, fusionner, sur ordinateur et téléphone, contre un faux GitHub dont les dépôts sont de vrais dépôts Git (voir [docs/code.md](docs/code.md) § 7) |
| Installer un harness | `cargo test -p binome-agents installer`, `cargo test -p binome-server harness`, `web/src/harness.test.ts`, `web/e2e/harness.spec.ts` | Installations, échec et reprise, annulation, connexion dans un terminal, avec un faux npm et de faux harness : ni réseau ni compte (voir [docs/harness-serveur.md](docs/harness-serveur.md)) |
| Terminal | `cargo test -p binome-server terminal`, `web/e2e/terminal.spec.ts` | Un vrai shell dans un PTY, sa taille, sa reprise, sa fin et celle de ses tâches ; qui peut l'ouvrir et où, avec le faux moteur de conteneurs (voir [docs/terminal.md](docs/terminal.md)) |
| Copies de travail | `cargo test -p binome-server copies` | Copier, mettre à jour, fusionner, reprendre, liens et permissions, puis les outils et les gestes de l'humain de bout en bout (voir [docs/copies.md](docs/copies.md)) |
| Partage entre fils | `cargo test -p binome-partage`, `cargo test -p binome-server --test chat dossiers_de_fils` | Un dossier par fil, réunion dans le projet, conflits, secours, passage d'une machine à l'autre, restes d'une machine arrêtée de force, liens et contenus hostiles, avec le vrai Git (voir [docs/partage-fils.md](docs/partage-fils.md)) |
| Pannes et pause | `cargo test -p binome-server pannes`, `cargo test -p binome-store secours`, `web/e2e/pannes.spec.ts` | Harness qui plante, modèle à sa limite, liste de secours épuisée, agent en pause, avec le faux harness (voir [docs/pannes.md](docs/pannes.md)) |
| Rôles et instantanés | `cargo test -p binome-server roles`, `cargo test -p binome-server --test chat instantanes`, `web/e2e/roles.spec.ts` | Consigne et droits d'un rôle, rôle donné dans un fil, montage en lecture seule, repartir d'un résumé gardé (voir [docs/roles.md](docs/roles.md)) |
| Coûts et budgets | `cargo test -p binome-server couts`, `cargo test -p binome-store conso`, `cargo test -p binome-agents depense`, `cargo test -p binome-prix`, `web/e2e/equipe.spec.ts` | Dépense de chaque tour, plafond atteint puis relancé, mode économie, carte Équipe, avec le faux harness (voir [docs/couts.md](docs/couts.md)) |
| File de tâches | `cargo test -p binome-core taches`, `cargo test -p binome-server --test chat file`, `web/e2e/file-de-taches.spec.ts` | Tâches données une à une aux agents libres, rôle voulu, tâche rendue, bloquée ou reprise, pause, arrêt d'urgence, réouverture (voir [docs/file-de-taches.md](docs/file-de-taches.md)) |
| Apprentissage | `cargo test -p binome-server --test chat apprentissage`, `web/src/bibliotheques/apprendre.test.ts`, `web/e2e/apprentissage.spec.ts` | Consigne à trois niveaux, dates des révisions, calibration, débat tranché et gardé en mémoire, badge, avec le faux harness (voir [docs/apprentissage.md](docs/apprentissage.md)) |
| Mode tournoi | `cargo test -p binome-server tournoi`, `web/src/tournoi.test.ts`, `web/e2e/tournoi.spec.ts` | Même tâche à plusieurs modèles, travaux comparés, l'un gardé puis annulé, juge, arrêt, réouverture, avec le faux harness (voir [docs/tournoi.md](docs/tournoi.md)) |
| Fichiers réservés | `cargo test -p binome-server reserves` | Un agent réserve, un autre le sait et est signalé s'il écrit quand même, libération par l'agent, l'humain ou le temps (voir [docs/reserves.md](docs/reserves.md)) |
| Navigateur des agents | `cargo test -p binome-server navigateur`, `web/e2e/navigateur-agents.spec.ts` | Accords, réseau filtré, gestes, onglets, dialogues, main de l'humain, avec un faux Chromium en Node puis un vrai (voir [docs/navigateur.md](docs/navigateur.md)) |
| Flux de travail | `cargo test -p binome-flux`, `cargo test -p binome-server --test chat flux`, `web/e2e/flux.spec.ts` | Vérification et ordre des étapes, chaque sorte d'étape contre le faux harness, déclencheurs, arrêt et reprise, validation d'un flux d'agent ; un flux dessiné à la souris, lancé, suivi et arrêté (voir [docs/flux.md](docs/flux.md)) |
| Carte Hublot | `cargo test -p binome-hublot`, `cargo test -p binome-server --test chat hublot`, `web/src/hublot/`, `web/e2e/hublot.spec.ts` | Partage d'une vidéo entre pages, qui a la main, gestes et images des agents, avec un faux bureau au bout du tunnel (voir [docs/hublot.md](docs/hublot.md)) |
| Back-end des cartes, tunnels et documents | `cargo test -p binome-core cartes`, `cargo test -p binome-server --lib cartes`, `cargo test -p binome-server --test chat backend`, `web/src/backend.test.ts`, `web/e2e/backend.spec.ts` | Le vrai programme Python ou JavaScript d'une carte derrière un faux moteur de conteneurs : appels, erreurs, relances, arrêt, bus, droits accordés ou refusés, journal, données gardées 30 jours, page et éditeur (voir [docs/back-end.md](docs/back-end.md)) |
| Rust des cartes et des flux | `cargo test -p binome-carte`, `cargo test -p binome-core --test thermique --test modules_livres`, `cargo test -p binome-server --test chat rust`, `web/src/cartes/module-rust.test.ts`, `web/e2e/rust.spec.ts` | Un module compilé (par un faux Cargo), ses erreurs dans la carte, le dernier qui marchait gardé, les crates permises, une étape de flux, les modules livrés et leur empreinte (voir [docs/rust.md](docs/rust.md)) |
| Unitaires front | `cd web && npm test` | Schéma, API, synchronisation (WebSocket simulé), pont des cartes des deux côtés (`postMessage` simulé, bus et fichiers compris), dépôt et collage de fichiers, droits et chien de garde des cartes, avec Vitest |
| Serveurs MCP ajoutés | `cargo test -p binome-store serveurs_mcp`, `cargo test -p binome-server --test chat serveurs`, `web/e2e/serveurs-mcp.spec.ts` | Ce que le faux harness reçoit à l'ouverture de sa session, secrets placés et jamais montrés, réseau filtré, réglages (voir [docs/serveurs-mcp.md](docs/serveurs-mcp.md)) |
| Services reliés | `cargo test -p binome-server connexions`, `cargo test -p binome-server --test chat services::`, `web/src/services.test.ts`, `web/e2e/services.spec.ts` | Le parcours OAuth entier contre un faux service (jamais un vrai compte), le renouvellement, la lecture seule, ce qu'un agent reçoit, l'écran (voir [docs/services-relies.md](docs/services-relies.md)) |
| Partage | `cargo test -p binome-core echange`, `cargo test -p binome-server --lib echange`, `cargo test -p binome-server --test chat partage`, `web/e2e/partage.spec.ts` | Un projet exporté puis importé sans secret ni accord, archives piégées (chemins, liens, bombes, doublons, versions), cartes, flux et rôles partagés sans rien écraser (voir [docs/partage.md](docs/partage.md)) |
| SDK des cartes | `cargo test -p binome-server --lib atelier`, `cargo test -p binome --test carte`, `web/src/cartes/sdk/sdk.test.ts`, `web/e2e/atelier.spec.ts` | Une carte écrite dans un dossier : gabarit, fautes dites, suivi des fichiers, banc d'essai, fichier à partager ; les types donnés à l'auteur sont ceux du pont (voir [docs/sdk-cartes.md](docs/sdk-cartes.md)) |
| Plugins | `cargo test -p binome-server --lib plugins`, `cargo test -p binome-server --test chat plugins`, `web/src/plugins.test.ts`, `web/e2e/plugins.spec.ts` | Un paquet lu comme une entrée non sûre, installé, allumé par projet, ses fichiers servis à ses seules cartes, emporté et retrouvé avec un projet (voir [docs/plugins.md](docs/plugins.md)) |
| Diagnostic du PC | `cargo test -p binome-server diagnostic`, `web/src/diagnostic.test.ts`, `web/e2e/diagnostic.spec.ts` | Chaque panne connue du PC donne sa cause et quoi faire, et le rapport ne porte ni secret ni dossier personnel (voir [docs/diagnostic.md](docs/diagnostic.md)) |
| Entretien | `cargo test -p binome-server entretien`, `cargo test -p binome-agents images`, `web/src/entretien.test.ts`, `web/e2e/entretien.spec.ts` | Ce que Binome garde sur le disque, nettoyé ligne par ligne sans toucher à ce qui sert ni à ce qui n'est pas à lui ; les versions plus récentes, vues dans un faux registre et jamais installées seules (voir [docs/entretien.md](docs/entretien.md)) |
| Notifications et résumé au retour | `cargo test -p binome-store bilan`, `cargo test -p binome-server resume`, `web/src/nouvelles.test.ts`, `web/e2e/nouvelles.spec.ts` | Ce qui attend, ce qui a échoué et ce qui a changé se disent une fois, sans citer de message, de commande ni de code ; la cloche mène au bon endroit, le résumé s'ouvre et s'écarte (voir [docs/notifications.md](docs/notifications.md)) |
| À plusieurs sur un projet | `cargo test -p binome-server acteur`, `cargo test -p binome-server --test chat plusieurs`, `web/e2e/plusieurs.spec.ts`, `web/e2e/acces.spec.ts` | Chacun garde son nom dans les présents, le fil, le journal, les gestes et les accords, et peut en changer sans quitter le projet (voir [docs/acces-distant.md](docs/acces-distant.md)) |
| Navigateur | `cd web && npm run build && npm run e2e` | Deux onglets Chromium sur le vrai moteur (Playwright), avec le faux harness, le faux `podman` (`web/e2e/harnais`) et un coffre à secrets en mémoire (`BINOME_TROUSSEAU=memoire`) ; micro simulé, faux modèle servi en local et faux moteur pour la voix ; l'origine des cartes sur le port 7173 (une carte qui affiche un état modifié par un agent, une carte qui tente `fetch` vers l'API et `parent.document` et échoue, une carte figée, l'éditeur et l'historique ; une carte « Curseur » d'un sous-canevas qui pilote une carte « Graphique » d'un autre par le bus, et la dernière valeur à l'ouverture ; une carte liée à un fichier qui le relit quand il change sur le disque, agrandir, plein écran et Échap, un fichier glissé dans le canevas et une image collée, copiés dans le dossier de travail avec leur carte, voir [docs/cartes.md](docs/cartes.md)) |
| Téléphone | `cd web && npx playwright test telephone` | Écran de 390 et 360 px, doigts simulés (déplacement, pincement, appui long), cibles de 44 px, approbations et arrêt au pouce, page « injoignable » sans réseau (voir [docs/telephone.md](docs/telephone.md)) |
| Prévenir, Binome fermé | `cargo test -p binome-server --lib sonner`, `cargo test -p binome-server --test chat sonner` et `cd web && npx playwright test sonner` | Chiffrement comparé à l'exemple de la RFC 8291, ce qui sonne et ce qui se tait, faux service de notifications, abonnement propre à chaque appareil, partage reçu et raccourcis (voir [docs/sonner.md](docs/sonner.md)) |
| Accès distant | `cargo test -p binome-server acces`, `cargo test -p binome-store acces`, `cargo test -p binome associer`, `web/e2e/acces.spec.ts` | Fermé par défaut, code à usage unique, jeton refusé après retrait, droits d'un appareil et du propriétaire, cartes et aperçus en HTTPS, faux `tailscale`, certificat local vérifié par un client TLS (voir [docs/acces-distant.md](docs/acces-distant.md)) |
| Machines reliées | `cargo test -p binome-connecteur`, `cargo test -p binome-server --test chat machines`, `cargo test -p binome --test connecter`, `web/src/machines.test.ts`, `web/e2e/machines.spec.ts` | Un PC s'inscrit avec un code, se voit partir et revenir, se retire ; code déjà pris, serveur imité, coupures, accès fermé, appareil sans droit, avec la vraie commande `binome connecter` (voir [docs/connecteur.md](docs/connecteur.md)) |
| Conteneurs distants | `cargo test -p binome-distant`, `cargo test -p binome --test connecter` | Un conteneur lancé sur un PC relié : entrée, sortie, code, arrêt, coupure, limites et projets du PC, secrets, sockets du filtre, contre un faux moteur ; un agent sur un PC, son travail et son retour après une coupure, le PC éteint ou tué en plein tour ([docs/eteindre.md](docs/eteindre.md)), entre deux programmes ; essai avec un vrai Podman ignoré d'office (voir [docs/conteneurs-distants.md](docs/conteneurs-distants.md)) |
| Installation sur un serveur | `installation/tests/lancer.sh`, `cd installation && shellcheck -x *.sh tests/*.sh`, `cargo test -p binome --test serveur` | Installer, mettre à jour et retirer dans un faux système, sans droits ; le moteur lancé comme par systemd garde ses secrets (voir [docs/installation-serveur.md](docs/installation-serveur.md)) |
| Workers | `installation/tests/lancer.sh worker`, `cargo test -p binome worker`, `cargo test -p binome-server programme`, `web/e2e/machines.spec.ts` | La commande copiée télécharge le programme, vérifie son empreinte et inscrit la machine ; service, mise à jour, inscription ratée et retrait dans un faux système (voir [docs/workers.md](docs/workers.md)) |
| Barrière renforcée | `installation/tests/lancer.sh barriere`, `cargo test -p binome-agents barriere`, `cargo test -p binome-server --test chat barriere::` | Les conteneurs d'un projet partent dans gVisor, avec leurs limites, ou ne partent pas ; gVisor vérifié avant d'être posé (voir [docs/barriere.md](docs/barriere.md)) |
| Mutation Rust | `git diff main... -- 'crates/*.rs' > d.diff && cargo mutants --in-place --in-diff d.diff` | Chaque mutant des lignes changées doit être tué par un test |
| Mutation front | `cd web && npx stryker run --mutate <fichiers changés>` | Score Stryker ≥ 95 % (rapport dans `web/reports/mutation`) |

Sur une PR, la CI ne mute que ce que la PR change ; la mutation complète (`cargo mutants --in-place`, `npm run mutation`) tourne chaque nuit sur `main`, celle de Rust par douzièmes, soit tout en douze nuits, et à la demande (onglet Actions, « Run workflow »).

D'un envoi à l'autre d'une même PR, la CI ne remute que ce qui n'est pas déjà tué. Côté Rust, `.github/mutants.sh` retient chaque mutant tué avec une empreinte du texte de sa fonction : la fonction change, il est remuté ; elle se déplace seulement, il ne l'est pas. Le travail `mutants-plan` compte ce qui reste et choisit le nombre de machines (une pour 20 mutants, 16 au plus, aucune s'il ne reste rien). Côté front, c'est `stryker run --incremental`. Les autres tests restent complets à chaque envoi. Essai du script : `.github/mutants-essai.sh`.

Ce raccourci peut laisser passer, jusqu'à la mutation complète sur `main` : un mutant Rust déjà tué dont le test a été affaibli ou supprimé depuis, ou dont le résultat dépend de code changé hors de sa fonction (une fonction appelée, un type, une constante) ; un mutant tué par hasard, par un test instable ; côté front, un changement dans un fichier autre que le fichier muté et ses tests. Pour tout remuter sur une PR, supprimer ses caches `mutants-<numéro>-…` et `stryker-<numéro>-…` (onglet Actions, « Caches »).

Un mutant équivalent (qui ne change pas le comportement) est marqué dans le code avec la raison : `// Stryker disable next-line …` côté TypeScript, `#[mutants::skip]` côté Rust.

`cargo mutants` ne lance que les tests de la crate mutée. Quelques fonctions du serveur font travailler un agent sur un PC relié, et seul le test entre les deux programmes (`crates/binome/tests/connecter.rs`) les exerce : le travail `mutants-connecter` les mute à part, avec ce test. Leur liste et la commande sont dans `.cargo/mutants-connecter.toml`.

## Organisation

| Dossier | Rôle |
| --- | --- |
| `crates/binome-core` | Schéma du projet (document Loro), opérations typées, protocole WebSocket |
| `crates/binome-store` | Un dossier par projet : instantané Loro, index JSON, journal SQLite signé par acteur |
| `crates/binome-agents` | Détection des harness du PC (Claude Code, Codex, pi, opencode, Qwen Code…) et des modèles locaux, poignée de main ACP, sessions, conteneurs (Podman, Docker) |
| `crates/binome-flux` | Les flux de travail sans les exécuter : modèle, vérification, gabarits, ordre des étapes, déclencheurs |
| `crates/binome-prix` | Les prix des modèles à l'API : tarif livré, recherche par harness, coût d'une tâche |
| `crates/binome-partage` | Le partage des fichiers entre fils : le dépôt Git propre à Binome, sans jamais lancer Git dans un dossier d'agent |
| `crates/binome-connaissances` | Découper, indexer et chercher : SQLite FTS5 pour les mots, Granite (`candle`) pour le sens ; ne sait rien du serveur |
| `crates/binome-voix` | Voix, dans les deux sens : outils de dictée du PC, catalogue et gestionnaire de modèles (partagé avec les modèles locaux à venir), audio en 16 kHz mono, détection de la parole, transcription Whisper (whisper-rs) et Parakeet (parakeet-rs), lecture à voix haute (Supertonic, Piper, serveur Kokoro) |
| `crates/binome-server` | Serveur axum : API, WebSocket temps réel, interface embarquée, sécurité locale, origine des cartes HTML/JS (second port), fichiers liés aux cartes et leur surveillance (`notify`) |
| `crates/binome` | Le binaire : options, ouverture du navigateur |
| `web/` | Interface SolidJS + TypeScript, Loro en WebAssembly |

## État

Jalon **M0 (socle)** : projets, sections, documents, canevas de notes et sous-canevas, synchronisation temps réel entre onglets, présence (curseurs, sélection), annuler/rétablir par acteur, journal des changements. Début du jalon **M1** : détection et connexion automatiques des harness du PC, menu Réglages (harness utilisés, modèle et effort par défaut de chaque harness, harness par défaut, thème Encre, Papier ou Système et accent, moteur de conteneurs), agents de chaque projet (nom, harness, modèle, effort ; plusieurs par harness possibles ; un nouveau projet reçoit « Assistant »), suppression de tout ce qu'on crée (un projet se supprime en tapant « supprimer <premier mot du nom> » et reste 30 jours dans `.corbeille/`). Les réglages sont dans `reglages.json`, à la racine des projets. La suite de M1 ouvrira des sessions ACP où ces agents travaillent dans le canevas.

Conversation avec les agents (moteur) : l'humain écrit dans le fil du projet, un message sans mention va à l'agent par défaut (le premier du projet), `@Nom` ou `@tous` réveillent les agents voulus, et une réponse d'agent qui mentionne un autre agent le réveille à son tour (garde-fou : réglage `relayLimit`, 8 par défaut). Chaque agent a sa session ACP, ses messages arrivent en direct (réflexion, outils, plan, texte), l'humain peut arrêter un agent ou tous et répondre aux demandes d'autorisation ; tout est gardé dans la table `messages` du `journal.sqlite` du projet. Le protocole WebSocket correspondant est décrit dans [docs/conversation.md](docs/conversation.md).

Fils (voir [docs/fils.md](docs/fils.md)) : un fil est un travail avec son contexte, et tout agent travaille dans plusieurs fils à la fois. L'humain en ouvre, et les agents en ouvrent sans demander, après avoir vu le prix de chacun (`lister_agents`, `ouvrir_fil`, `fermer_fil`). Un agent travaille dans un nombre limité de fils à la fois (`maxInstances`, 4 par défaut, 1 pour un modèle du PC) ; les autres attendent. Chaque fil autre que le principal a son dossier, réuni au projet à chaque tour (voir [docs/partage-fils.md](docs/partage-fils.md)).

Chaque session reçoit le serveur MCP Binome (pont stdio `binome mcp --url … --token …` sur le PC, `binome-mcp <url> <jeton>`, un petit script Node de l'image, dans un conteneur), avec entre autres les outils `ecrire`, `ouvrir_fil`, `fermer_fil`, `lire_fil`, `lister_fils`, `lister_agents`, `lister_dossiers` et `partager`. « Demander à l'agent » joint la sélection du canevas au message.

Canevas (voir [docs/canevas.md](docs/canevas.md)) : les agents lisent et modifient le canevas par les outils MCP `lister_canevas`, `lire_canevas`, `ajouter_note`, `modifier_element`, `supprimer_element`, `creer_sous_canevas` et `supprimer_canevas`, et leur consigne explique comment s'en servir.

Conteneurs : chaque session ACP d'agent tourne dans un conteneur Podman ou Docker (réglage « Conteneurs », automatique par défaut), où l'agent est root, avec le dossier de travail de son projet sur `/projet` (`espace-agents` par défaut, ou un dossier choisi par l'humain), ou le dossier de son fil. L'image de chaque harness se construit au premier lancement et se reconstruit quand sa recette change ; la configuration du harness (comptes, réglages, modèles) est copiée du PC, jamais montée. Le réseau du conteneur est filtré par défaut (voir la Sécurité ci-dessous). Voir [docs/conteneurs.md](docs/conteneurs.md).

Dossiers supplémentaires (voir [docs/dossiers.md](docs/dossiers.md)) : l'humain partage d'autres dossiers du PC avec les agents, dans les Réglages (tous les projets) et dans les Réglages du projet (qui s'ajoutent), en lecture seule par défaut ou en écriture ; chaque agent voit tous les dossiers ou une sélection. Ils sont montés sur `/dossiers/<nom>` (`:ro` en lecture seule) ; `/`, le dossier personnel entier, `~/.ssh`, `~/.gnupg` et le dossier des projets sont refusés, après normalisation du chemin. La consigne liste les dossiers et leur droit, l'outil MCP `lister_dossiers` les rappelle, et un changement relance la session au prochain message. Sur le PC, sans conteneur, les droits ne sont pas imposés : l'interface et la consigne le disent.

Serveurs MCP ajoutés (voir [docs/serveurs-mcp.md](docs/serveurs-mcp.md)) : l'humain donne aux agents d'autres serveurs MCP que celui de Binome (un logiciel de CAO, un service en ligne), par commande ou par adresse HTTP, dans les Réglages (proposés à tous les projets) et dans les Réglages du projet, en les saisissant ou en collant leur configuration JSON ; il coche les agents qui les reçoivent, et « Essayer » montre leurs outils ou pourquoi ils ne marchent pas. `${secret:NOM}` prend la valeur d'un secret du coffre au lancement. Dans un conteneur au réseau filtré, seuls l'hôte d'un serveur donné et les ports du PC déclarés s'ouvrent.

Services reliés (voir [docs/services-relies.md](docs/services-relies.md)) : l'humain relie Google (mail, agenda, Drive), Notion ou un autre service MCP distant par la page de connexion du service, sans jeton à copier. Le moteur garde l'accès dans le trousseau, le renouvelle et relaie les messages : tout harness s'en sert, aucun ne voit l'accès. Lecture seule d'office.

Sécurité (voir [docs/securite.md](docs/securite.md)) : chaque réglage existe à trois niveaux, application, projet et agent, et l'interface montre s'il est hérité ou remplacé (bouton « Hériter ») ; approbations par catégorie (demandes du harness, suppressions, push, accès réseau, flux d'agent) : demander à chaque fois (défaut), la première fois (retenu par projet et agent) ou automatique ; bouton « Arrêt d'urgence » toujours visible et raccourci `Ctrl+Shift+Backspace` (réglable), qui arrêtent agents, constructions d'image et conteneurs du projet ou de toute l'application (`POST /api/emergency-stop`) ; limites `--cpus` (moitié des cœurs) et `--memory` (4 Go) par conteneur ; projet archivé, où les agents sont arrêtés et en lecture seule. Réseau des conteneurs en liste blanche par défaut (fournisseur du modèle coché ; dépôts de paquets, forges Git, Hugging Face, registres de conteneurs et domaines perso à cocher), liste noire ou illimité : le conteneur tourne en `--network none` et sort par un proxy du moteur (filtrage `CONNECT`, `Host` et SNI) joint par des sockets unix et le relais `binome-relais` ; un domaine refusé propose « Autoriser ce domaine » dans le fil. Coffre à secrets dans le trousseau du système (rubrique « Secrets », application et projet), passés aux agents en variables d'environnement et masqués partout. Journal d'audit (outils MCP, commandes, réseau, approbations ; `GET /api/projects/{id}/audit`) consultable et filtrable. Notification système, à allumer, quand un agent a fini ou attend une approbation.

Contexte des agents (voir [docs/contexte.md](docs/contexte.md)) : le moteur lit l'usage annoncé par le harness (`usage_update` ACP) ou l'estime (4 caractères par jeton, marqué « ≈ »), et chaque agent a sa jauge dans la barre latérale (utilisé / max en chiffres, accent au-delà du seuil). Réglages « Contexte max » et « Compacter à » (80 % par défaut) par modèle dans les Réglages, remplaçables par projet et par agent. Au seuil, entre deux tours, l'agent écrit un résumé de passation (décisions, état, fichiers, suite), gardé au journal (table `handoffs`, `GET /api/projects/{id}/handoffs`) et relisible dans le détail du contexte ; puis le contexte est compacté par le `/compact` du harness s'il l'annonce, sinon par une session neuve qui reçoit le résumé avec sa consigne. Commandes du fil `/compacter`, `/vider`, `/contexte` et `/arreter`, pour un agent ou `@tous`, complétées avec celles des harness (`available_commands_update`).

Notifier l'agent, observer un élément (voir [docs/notifier.md](docs/notifier.md)) : le bouton « Notifier l'agent » de la barre du canevas, avec le compteur des changements en attente et le choix de l'agent (ou `@tous`), envoie à l'agent ce que l'humain a ajouté, supprimé, déplacé ou modifié depuis la dernière notification de cet agent (différence calculée en Rust sur l'historique Loro, seulement les changements de l'humain). Les agents observent un élément ou un canevas (`observer_element`, `ne_plus_observer`, `lister_observations`) : quand l'humain a fini (une seconde sans modification par défaut, réglage `observationDelay`), l'agent reçoit les changements, ou un fil s'ouvre avec une mission. Les observations sont dans le document du projet, marquées « observé par X » sur l'élément, et l'humain peut les retirer.

Saisie vocale (voir [docs/voix.md](docs/voix.md)) : bouton « Dicter » dans le champ de la conversation et touche « maintenir pour parler » (`Ctrl+Space`, réglable) ; Binome transcrit lui-même sur le PC (navigateur → moteur Rust → modèle local Whisper ou Parakeet, détection de la parole Silero VAD), et le texte arrive dans le champ sans être envoyé (réglable). Sans réseau, la dictée attend sur l'appareil et part une seule fois au retour. Sans modèle, le micro propose d'en installer un (catalogue figé : adresse, taille, SHA-256, licence ; téléchargement avec progression et reprise, dans `~/Binome/modeles/`, réglable) ou d'utiliser l'outil de dictée du PC (VoxType, hyprwhspr, omarchy, Superwhisper, Hex), dont les modèles déjà téléchargés servent aussi. Rien ne part sur Internet, sauf le téléchargement d'un modèle demandé.

Conversation vocale (voir [docs/conversation-vocale.md](docs/conversation-vocale.md)) : le bouton « Converser » garde le micro ouvert, chaque demande part à l'agent quand on se tait (pause et délai d'annulation réglables). Écoute qui suit le bruit de fond, « attends », « annule » et « arrête » sans modèle, condenseur facultatif (petit modèle local, réponse vérifiée, texte exact gardé), mode « Noter » qui remplit une carte Idées à trier. La voix n'approuve jamais une action sensible.

Lecture à voix haute (voir [docs/lecture.md](docs/lecture.md)) : un bouton « Lire » sur chaque message, avec une voix neuronale du PC (Supertonic 3 ; une voix Piper ou un serveur Kokoro déjà là servent aussi). En option : la réponse lue phrase par phrase pendant qu'elle s'écrit, une voix et une vitesse par agent, les réponses lues dans la conversation vocale. Parler ou écrire la fait taire.

Sauvegardes (voir [docs/sauvegardes.md](docs/sauvegardes.md)) : chaque projet est copié tout seul chaque jour (réglable) dans `~/Binome/sauvegardes`, la copie est relue, les fichiers inchangés sont des liens, et 7 jours puis 4 semaines sont gardés ; restauration en un clic, même d'un projet supprimé, avec l'état du moment sauvegardé juste avant. Le format des projets est numéroté : un projet ancien est sauvegardé puis converti à l'ouverture, un projet plus récent que Binome s'ouvre en lecture seule.

Palette et ligne du temps (voir [docs/reperes.md](docs/reperes.md)) : `Ctrl+K` (réglable, comme les autres raccourcis) trouve et fait n'importe quelle action, va à un canevas, une carte, un document ou un projet, et cherche dans le contenu ; « Revoir », dans les options du canevas, le montre moment par moment et sait le remettre comme avant.

Images et captures d'écran (voir [docs/captures.md](docs/captures.md)) : colle, dépose ou choisis une image dans la conversation, ou partage ton écran et captures-en un moment (`Ctrl+Alt+C`, réglable) ou un court clip, dont seules les images où l'écran change sont gardées ; recadre, floute sans retour et dessine avant l'envoi. `binome capture`, lié à un raccourci du bureau, prend l'image avec l'outil du PC et la met dans le message en cours, sans l'envoyer. Si l'agent ne lit pas les images, Binome le dit et en propose un autre.

Échanges entre cartes (voir [docs/echanges.md](docs/echanges.md)) : une façon standard de communiquer en temps réel, une valeur partagée (`binome.canal`), des événements typés, une question et sa réponse (`binome.appeler`, `binome.repondre`) ; un agent les lit dans `guide_echanges` et les essaie pour de vrai avec `essayer_carte`, qui ouvre la carte dans Binome, fait ses gestes et lui rend l'image, les erreurs et les événements. La consigne qui cadre les agents se récrit par application, projet ou agent.

Se repérer (voir [docs/reperes.md](docs/reperes.md)) : des cadres titrés qui groupent des cartes, se plient et se déplacent d'un bloc ; une minicarte, des signets partagés, « Tout ranger » ; les liens entre les cartes qui échangent, dessinés en direct ; chaque agent visible là où il travaille ; tout le canevas au clavier.

Modèles de cartes (voir [docs/modeles.md](docs/modeles.md)) : une bibliothèque de modèles livrés (Kanban, File de tâches, Tournoi, Tableau, Graphique, Diagramme, Vue 2D, Vue 3D, Électronique, Idées, et un canevas « Appareil électronique » déjà relié), du projet ou communs à tous les projets ; une carte posée est une copie, réglée par ses paramètres sans toucher au code, mise à jour sans écraser de changements ; une colonne de kanban peut réveiller un agent quand une tâche y arrive, ou donner ses tâches aux agents libres selon leur rôle (voir [docs/file-de-taches.md](docs/file-de-taches.md)). Les agents les trouvent et les gardent par `lister_modeles`, `lire_modele`, `creer_carte` et `enregistrer_modele`.

Un back-end dans une carte (voir [docs/back-end.md](docs/back-end.md)) : un programme Python, JavaScript ou une image, dans son propre conteneur, que la page appelle, avec des tunnels d'octets et des documents passés par référence.

Un bureau Linux dans une carte (voir [docs/hublot.md](docs/hublot.md)) : Hublot, sans carte graphique, regardé en direct ou en images fixes, où les agents cliquent et tapent, et où l'humain prend la main.

Du Rust dans les cartes et les flux (voir [docs/rust.md](docs/rust.md)) : un module compilé en WebAssembly dans un conteneur, ses erreurs lisibles dans la carte, deux modèles livrés qui marchent sans conteneur.

Flux de travail (voir [docs/flux.md](docs/flux.md)) : quatorze sortes d'étapes, branches en parallèle, boucles bornées, sous-flux, essai d'une étape seule, historique et arrêt ; huit déclencheurs en plus du bouton ; les agents les lisent, les écrivent (avec l'accord de l'humain) et les lancent par MCP, une carte par `binome.flux.lancer`. Le déclencheur « avant l'envoi de code » relit ce qu'un push emporte, avant l'accord de l'humain.

Code et Git (voir [docs/code.md](docs/code.md)) : une carte « Code » suit en direct ce que les agents changent, garde une version de chaque tour (sans toucher au dépôt du projet), l'annule en entier, par fichier ou par bloc ; l'humain y modifie, propose, cite et commente, commite, récupère et pousse. Au réglage « Diagnostics du code », un serveur de langage déjà installé y souligne les erreurs. Un agent commite et pousse avec son accord. Git tourne dans un conteneur sans réseau quand les agents y sont ; seul l'envoi part du PC.

Fichiers (voir [docs/fichier.md](docs/fichier.md)) : une carte « Fichier » montre n'importe quel fichier du projet : Markdown, PDF (pdf.js, servi par Binome), page HTML isolée, image, table, classeur, diagramme, son, vidéo, texte. Elle suit ses changements sans perdre la page ni le zoom, et relit, compare (lignes, images ou pages de PDF) ou remet ses versions ; un formulaire PDF s'y remplit et s'enregistre. Un fichier déposé dans le canevas s'y ouvre, et un agent en ouvre un chez l'humain avec `montrer_fichier`. L'humain annote ce qu'il voit ; les agents lisent ses remarques (`annotations`) et y répondent (`repondre_annotation`). Un document de bureau (docx, pptx, odt…) se montre en PDF, converti par LibreOffice dans un conteneur sans réseau, dont l'image ne se construit qu'à la demande de l'humain.

Connaissances (voir [docs/connaissances.md](docs/connaissances.md)) : fichiers, PDF, cartes, documents, messages et mémoire du projet s'indexent sur le PC et se retrouvent en une question, avec leur source. Les agents cherchent avec `chercher` et `lire_source`, chacun dans ce qu'il peut déjà lire, et gardent des notes communes avec `retenir` et `oublier`. La recherche se fait par les mots, et par le sens si un petit modèle local est installé. Les archives exportées de ChatGPT et de Claude s'y importent et se cherchent avec le reste (voir [docs/historique.md](docs/historique.md)).

Méthodes (voir [docs/methodes.md](docs/methodes.md)) : des manières de faire écrites une fois, au format Agent Skills, dans `.agents/skills/` du projet ou pour tous les projets. L'agent en reçoit la liste au début, puis le nom des plus proches avec chaque demande, et ouvre celle qui sert ; une méthode peut aussi suivre l'usage d'un outil.

Recherche sur le web (voir [docs/recherche.md](docs/recherche.md)) : plusieurs agents cherchent en même temps, un autre recoupe, et une carte garde la réponse avec ses sources.

Terminal (voir [docs/terminal.md](docs/terminal.md)) : une carte ouvre à l'humain, et à lui seul, un shell dans le conteneur du projet ou d'un agent, ou sur le PC s'il l'a permis. Il survit au rechargement de la page.

Copies de travail (voir [docs/copies.md](docs/copies.md)) : au réglage « Dossier de travail des agents », un agent peut travailler dans sa propre copie des fichiers. Un fil peut aussi le demander. Plusieurs avancent en même temps sans se gêner, et leur travail n'entre dans le projet qu'une fois relu, depuis la carte Code ou sur demande de l'agent. Une reprise est une version : elle s'annule.

Rôles (voir [docs/roles.md](docs/roles.md)) : architecte, relecteur, testeur, avocat du diable, ou les tiens ; un rôle donne à un agent une consigne, un modèle conseillé et des droits, et sert à tous les projets.

Pannes (voir [docs/pannes.md](docs/pannes.md)) : un harness qui plante est relancé une fois, un modèle qui échoue ou atteint sa limite laisse la place au suivant d'une liste choisie par l'humain, et le fil le dit. Un agent se met en pause : ce qu'on lui écrit l'attend.

Coûts (voir [docs/couts.md](docs/couts.md)) : la carte Équipe montre ce que chaque agent coûte et ce qui reste des abonnements. Un budget se fixe pour l'application, un projet ou un agent ; atteint, il met l'agent en pause.

Tournoi (voir [docs/tournoi.md](docs/tournoi.md)) : une carte donne la même tâche à plusieurs modèles, chacun dans sa copie du projet ; on compare leurs changements, leur coût et leur temps, puis on garde un travail. Un flux peut servir de juge.

Fichiers réservés (voir [docs/reserves.md](docs/reserves.md)) : un agent dit aux autres sur quels fichiers il travaille ; si l'un d'eux y écrit quand même, le fil le dit et les deux agents sont prévenus.

Thème (voir [docs/theme.md](docs/theme.md)) : langage « Sillon » du guide UI/UX, thèmes Encre (sombre) et Papier (clair), un seul accent citron vert (un accent propre par projet ou pour l'application, corrigé à 4,5:1), polices embarquées, un seul fichier de jetons (`web/src/theme/jetons.css`) ; la feuille `/binome.css` (polices, jetons, composants de base) est servie pour les cartes HTML.

## Licence

Binome est un logiciel libre sous licence [AGPL-3.0](LICENSE) (`AGPL-3.0-only`) : on peut l'utiliser, le modifier et le partager, mais qui le distribue modifié ou le propose en ligne doit publier son code. Les bibliothèques, polices et modèles gardent leur propre licence.
