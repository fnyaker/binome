# Conversation avec les agents (étape 2, PR 5)

Vocabulaire : un **harness** est le programme du PC (Claude Code, pi, opencode…) ;
un **agent** est un participant IA du projet (`ProjectAgent` : id, nom, harness,
modèle, effort). Le premier agent du projet est l'agent par défaut.

## Règles

- Tout message vit dans un **canal**. PR 5 : un seul canal, `"fil"`, qui réunit
  l'humain et tous les agents. (PR 6 : canaux privés entre agents.)
- **Qui reçoit** : un message est remis à un agent si
  1. il le mentionne : `@Nom` (insensible à la casse ; les noms peuvent contenir
     des espaces, on prend la correspondance la plus longue) ou `@tous` ;
  2. ou il vient d'un humain dans le fil sans aucune mention → agent par défaut.
  L'auteur ne reçoit jamais son propre message. Un agent absent du projet ou
  dont le harness est désactivé/introuvable : message système d'erreur (relances
  et modèles de secours : [pannes.md](pannes.md)).
- **Réponse** : au début d'un tour, le moteur crée un message de l'agent
  (`status: "streaming"`) dans le canal de la demande ; les morceaux arrivent en
  direct ; à la fin il passe à `done` (ou `cancelled` / `error`) puis suit les
  mêmes règles de remise (une réponse qui mentionne `@Critique` réveille Critique).
- **File d'attente** : un agent occupé garde les messages reçus ; ils partent
  groupés en un seul `session/prompt` au tour suivant.
- **Garde-fou** : un compteur par projet compte les messages d'agents remis à
  d'autres agents depuis le dernier message humain. À `relayLimit` (réglage
  global, défaut 8), on ne remet plus et on publie un message système :
  « Les agents ont échangé 8 messages sans toi : écris un message pour les
  relancer. » Tout message humain remet le compteur à zéro.
- **Consigne** : le premier prompt d'une session commence par un bloc texte :
  « Tu es l'agent « {nom} » du projet Binome « {projet} ». Participants :
  l'humain {humain} et les agents {liste}. Pour t'adresser à quelqu'un, écris
  @Nom ; sans mention, ta réponse reste dans le fil sans réveiller personne. »
  Dans un conteneur, la consigne ajoute : « Tu travailles dans un conteneur où
  tu es root : tu peux installer des paquets et lancer des commandes. Seul
  /projet est partagé avec le PC de l'humain ; ce que tu mets ailleurs
  disparaît à la fin de la session. »
- Chaque message remis est présenté ainsi : `[fil] {auteur} : {texte}`.

## Sessions ACP (crate binome-agents, module `session`)

- Un processus de harness **par agent**, lancé au premier message qu'il reçoit,
  `cwd` = `<données>/<projet>/espace-agents/` (créé vide). Par défaut (réglage
  `containers`), le processus est `<podman|docker> run …` : le harness tourne dans
  un conteneur où ce dossier est monté sur `/projet`, et `session/new` reçoit
  `cwd: "/projet"` (le dossier que le harness voit). Avec `containers: "off"`, c'est
  la commande ACP du harness détecté, lancée sur le PC, et `session/new` reçoit le
  vrai dossier. Voir [conteneurs.md](conteneurs.md).
- `initialize` (clientCapabilities : fs et terminal à false), `session/new`
  (`mcpServers: []`), puis `session/set_config_option` pour le modèle (option
  de catégorie `model`) et l'effort (`thought_level`) s'ils sont choisis et
  différents de la valeur courante.
- `session/prompt` ; notifications `session/update` traduites :
  `agent_message_chunk` → morceau `text` ; `agent_thought_chunk` → morceau
  `thought` ; `tool_call` / `tool_call_update` → activité `tool` (id, titre,
  état) ; `plan` → activité `plan`. Les autres sont ignorées.
- Requêtes de l'agent : `session/request_permission` → demande à l'humain ;
  réponse `{ "outcome": { "outcome": "selected", "optionId": … } }` ou
  `{ "outcome": { "outcome": "cancelled" } }`. Toute autre requête → erreur
  JSON-RPC -32601.
- Stop : notification `session/cancel` ; les demandes d'autorisation en cours
  reçoivent `cancelled`.
- `session/new` en erreur d'authentification (code -32000 ou message contenant
  « auth »), ou `session/prompt` par le code -32000 → état `needsAuth` avec
  détail, et la commande pour se reconnecter si on la connaît.
- Les processus d'un projet s'arrêtent quand la salle du projet se ferme ou que
  le projet est supprimé ; un agent retiré ou modifié (harness, modèle, effort)
  voit sa session relancée au message suivant.

## Stockage

Table `messages` dans le `journal.sqlite` du projet : id, channel, author_id,
author_name, author_kind, text, thought, at, status, activities (JSON). Les
morceaux ne sont pas écrits un par un : le message est enregistré à sa
création et à sa fin.

## Protocole WebSocket (JSON, camelCase, champ `type`)

Types partagés :

```ts
type ChatMessage = {
  id: string; channel: string;
  authorId: string; authorName: string; authorKind: "human" | "agent" | "system";
  text: string; thought: string; at: string; // RFC 3339
  status: "streaming" | "done" | "cancelled" | "error";
  activities: Activity[];
};
type Activity =
  | { kind: "tool"; id: string; title: string; status: "pending" | "in_progress" | "completed" | "failed" }
  | { kind: "plan"; id: "plan"; entries: { content: string; status: "pending" | "in_progress" | "completed" }[] };
type AgentState = "idle" | "starting" | "thinking" | "waiting" | "needsAuth" | "error";
type PermissionOption = { optionId: string; name: string; kind: "allow_once" | "allow_always" | "reject_once" | "reject_always" };
```

Client → moteur :

- `{ type: "say", channel: "fil", text }`
- `{ type: "stop", agentId?: string }` (absent : tous)
- `{ type: "permit", requestId, optionId: string | null }` (null : refuser)
- `{ type: "emergencyStop", scope?: "project" | "app" }` : arrêt d'urgence
  (voir [securite.md](securite.md))
- `{ type: "notify", agentId?: string, all?: boolean }` : bouton « Notifier
  l'agent » (voir [notifier.md](notifier.md))

Moteur → clients (diffusés à tous les onglets du projet) :

- `{ type: "history", messages: ChatMessage[], agents: { agentId, state, detail }[], permissions: Permission[] }`
  envoyé juste après `welcome` (200 derniers messages ; les autres, voir « Lire le fil »).
- `{ type: "message", message: ChatMessage }` : nouveau message ou remplacement
  complet (même id).
- `{ type: "chunk", messageId, kind: "text" | "thought", text }` : à ajouter.
- `{ type: "activity", messageId, activity: Activity }` : remplace l'activité de
  même id (ou l'ajoute).
- `{ type: "agentState", agentId, state: AgentState, detail: string | null }`
- `{ type: "permission", requestId, agentId, messageId, title, options: PermissionOption[], kind, remember }`
  (`kind` : catégorie d'approbation, `remember` : mode « la première fois » ;
  une demande du harness passe d'abord par son mode d'approbation, voir
  [securite.md](securite.md))
- `{ type: "permissionDone", requestId }`
- `{ type: "pending", counts: { [agentId]: number } }` : changements de
  l'humain en attente pour chaque agent, envoyé juste après `history` puis à
  chaque changement (voir [notifier.md](notifier.md))

## Faux harness de test

Binaire `binome-faux-harness` (crate binome-agents, `src/bin/`). `--version`
→ `faux-harness 1.0`. Sinon parle ACP sur stdio, propose les options `model`
(`rapide` « Rapide », `fort` « Fort ») et `thought_level` (`bas`, `haut`).
Selon le dernier message reçu dans le prompt :

- par défaut : une réflexion « Je réfléchis. », une activité outil
  « Lecture du canevas » (pending puis completed), puis la réponse
  « Reçu : {texte} [modèle {valeur}] » en trois morceaux ;
- contient `permission` : demande une autorisation (options allow_once
  « Autoriser », reject_once « Refuser ») et répond « Autorisé » ou « Refusé » ;
- contient `lent` : envoie un morceau « . » toutes les 100 ms pendant 20 s ;
  sur `session/cancel`, s'arrête et répond `stopReason: "cancelled"` ;
- contient `relaie à @X` : sa réponse contient « @X ».

# PR 6 : canaux privés, serveur MCP Binome, « Demander à l'agent »

## Canaux

- Un canal privé : `Channel { id, name, members: [agentId], createdBy, at }`.
  `id` = identifiant aléatoire ; `name` unique dans le projet (insensible à la
  casse), par défaut les noms des membres joints par « · » (ex. « Critique ·
  Rédacteur »). Le canal `"fil"` existe toujours et n'est pas dans la table.
- Stockage : table `channels` du `journal.sqlite` du projet.
- L'humain voit tous les canaux, peut y écrire et en créer (choix des agents).
- **Remise dans un canal privé** : à tous les agents membres sauf l'auteur,
  sans mention nécessaire. Une mention d'un agent non membre est ignorée dans
  un canal privé.
- **Réponse** : chaque agent garde une file **par canal** ; un tour traite les
  messages en attente d'un seul canal et sa réponse va dans ce canal. Les
  canaux sont servis dans l'ordre d'arrivée de leur premier message en attente.
- Présentation dans le prompt : `[#{nom du canal}] {auteur} : {texte}` (`[fil]`
  pour le fil).
- Le garde-fou `relayLimit` compte les relais d'agent à agent tous canaux
  confondus ; tout message humain, dans n'importe quel canal, le remet à zéro.
- La consigne du premier tour ajoute : « Tu as des outils MCP Binome :
  ecrire, ouvrir_canal, lire_canal, lister_canaux, lister_agents. Dans un
  canal privé, tes réponses vont à tous ses membres. »
- Elle finit par la recherche dans le projet, la mémoire et le projet en bref (sous-canevas,
  dossiers, notes de la mémoire ; 2 000 caractères au plus) : voir
  [connaissances.md](connaissances.md) § 3.

## Serveur MCP Binome

- Le moteur répond au JSON-RPC MCP sur `POST /api/projects/{id}/mcp?agent={agentId}`
  (jeton de session en en-tête `x-binome-token`, comme le reste de l'API).
  Méthodes : `initialize` (renvoie `protocolVersion` demandé ou
  `"2025-06-18"`, `capabilities: { tools: {} }`, `serverInfo: { name:
  "binome", version }`), `notifications/initialized` (rien), `ping`,
  `tools/list`, `tools/call`. Méthode inconnue → erreur -32601. Une
  notification (sans `id`) → réponse HTTP 202 sans corps.
- Résultat d'un outil : `{ content: [{ type: "text", text }], isError: bool }`.
- Outils (schémas JSON d'entrée dans `tools/list`, descriptions en français) :
  - `ecrire { canal: string, texte: string }` : publie dans `"fil"` ou dans un
    canal (nom ou id) dont l'agent est membre ; suit les règles de remise.
  - `ouvrir_canal { agents: string[], texte: string, nom?: string }` : crée un
    canal avec l'agent appelant + les agents nommés (noms d'agents du projet),
    y publie `texte`, renvoie le nom du canal. Si un canal avec exactement ces
    membres existe déjà, il est réutilisé.
  - `lire_canal { canal: string, nombre?: number (défaut 20, max 100) }` : les
    derniers messages, une ligne `[heure] auteur : texte` chacun.
  - `lister_canaux {}` : le fil + les canaux dont l'agent est membre, avec
    leurs membres.
  - `lister_agents {}` : nom, harness, modèle de chaque agent ; « (toi) » pour
    l'appelant.
  - `lister_dossiers {}` : le dossier de travail et les dossiers supplémentaires
    de l'agent, leur emplacement et leur droit (voir [dossiers.md](dossiers.md)).
- Pont stdio : sous-commande `binome mcp --url <url complète de l'endpoint>
  --token <jeton>` sur le PC ; dans un conteneur, `binome-mcp <url> <jeton>`, un
  script Node sans dépendance (`crates/binome-agents/src/binome-mcp.js`, installé
  dans l'image) qui fait exactement la même chose. Le pont lit des lignes
  JSON-RPC sur stdin, POSTe chacune, écrit la réponse (s'il y en a une) sur
  stdout, une ligne par réponse ; il se termine à la fin de stdin. Une erreur HTTP devient une erreur JSON-RPC
  (-32603) pour les requêtes.
- `session/new` reçoit `mcpServers: [{ name: "binome", command: <binome>,
  args: ["mcp", "--url", …, "--token", …], env: [] }]` ; dans un conteneur :
  `{ name: "binome", command: "binome-mcp", args: [url, jeton], env: [] }`. Le chemin du binaire
  vient de `AppState` (`mcp_command`), fixé par `main.rs` à
  `std::env::current_exe()` ; absent → `mcpServers: []` (et la consigne ne
  parle pas des outils), sauf dans un conteneur, où le pont est celui de
  l'image. Le port vient de l'adresse d'écoute réelle.

## « Demander à l'agent »

- `say` accepte `context?: ContextItem[]` avec `ContextItem { id, kind: "note"
  | "canvas" | "document", title: string, text: string }` (texte tronqué à
  4 000 caractères par élément côté client).
- `ChatMessage` gagne `context: ContextItem[]` (vide par défaut, persisté).
- Dans le prompt, le message est suivi d'un bloc : `Contexte joint :\n- {kind}
  « {title} » ({id}) :\n{text}`.
- UI : avec une sélection sur le canevas, un bouton « Demander à l'agent »
  ouvre le panneau, joint la sélection (puces « 📎 titre » retirables) et met
  le focus dans la saisie.

## Protocole WebSocket (ajouts)

Client → moteur :
- `{ type: "say", channel, text, context?, images? }` (`channel` = `"fil"` ou id de
  canal ; `images: ImageRef[]`, déjà envoyées au moteur, voir [captures.md](captures.md))
- `{ type: "openChannel", name?: string, members: string[] }` (ids d'agents ;
  au moins un)

Moteur → clients :
- `history` gagne `channels: Channel[]`.
- `{ type: "channel", channel: Channel }` : canal créé (ou renommé).
- `ChatMessage` gagne `images?: ImageRef[]`, `ImageRef { id, name, mime, size }`.
- `{ type: "agentImages", agentId, images: boolean | null }` : la session de
  l'agent lit-elle les images (`null` : pas de session) ; aussi dans `history`.
- `{ type: "captures", captures: ImageRef[] }` : captures de `binome capture` en
  attente ; envoyé à l'ouverture s'il y en a, puis à chaque changement.

## Faux harness (ajouts)

- `BINOME_FAUX_SESSION_LOG`, s'il est défini, désigne un fichier où chaque
  `session/new` reçu est ajouté (une ligne JSON : `cwd` et `mcpServers`).
- Retient `mcpServers` de `session/new`. S'il y en a un, il le lance, fait
  `initialize` + `notifications/initialized`, et selon le dernier message :
  - `outil:ecrire <canal> <texte…>` → `tools/call ecrire` ;
  - `outil:ouvrir <Nom1,Nom2> <texte…>` → `tools/call ouvrir_canal` ;
  - `outil:lire <canal>` → `tools/call lire_canal` ;
  - `outil:agents` → `tools/call lister_agents`.
  Sa réponse texte contient alors `Outil : {texte du résultat}`.
- Le texte « Contexte joint » reçu est repris dans la réponse : `Contexte : {n}
  élément(s)`.
- Avec `--images`, il annonce `promptCapabilities.image` et répond `Images : {type}
  ({longueur})` ; sans, il refuse un prompt qui en contient.

# Chantier 2 : contexte, compactage, résumés de passation

Détail dans [contexte.md](contexte.md). En bref :

- Sessions ACP : `initialize` annonce `clientCapabilities.session.compaction` ;
  `usage_update`, `compaction_update` et `compaction_summary_chunk` deviennent
  les évènements `Usage` et `Compaction` ; les commandes annoncées par
  `available_commands_update` sont gardées, même hors d'un tour.
- Protocole WebSocket : chaque agent de `history` gagne `context` et
  `commands` ; nouveaux messages `{ type: "context", agentId, context }` et
  `{ type: "commands", agentId, commands }`.
- Fil : `/compacter`, `/vider`, `/contexte`, `/arreter` (pour un agent ou
  `@tous`) sont traitées par Binome ; une autre commande annoncée par le
  harness lui est envoyée telle quelle.
- Faux harness : annonce la commande `compact` (sauf avec `--sans-compact`),
  répond à `usage:<utilisé>/<taille>`, à `/compact`, à `compacte-seul` et à la
  demande de résumé de passation.

# Suivre les agents et travailler ensemble

## Suivre en direct

- `Activity` (outil) gagne `category?` (catégorie ACP), `detail?` (ce que l'outil
  a lu, changé ou affiché : secrets masqués, puis début et fin au-delà de
  4 000 caractères) et `at?` : sa place dans le texte du message, en unités
  UTF-16, `0` si absent. L'interface montre le texte et les outils dans l'ordre
  où ils sont venus (`web/src/activite.ts`). Le moteur sépare par un paragraphe
  le texte d'avant et d'après un outil, et ne rediffuse pas une notification
  qui ne change rien.
- Un outil de Binome porte un titre en clair (« Lit le canevas »), de la table
  `LIBELLES` de `mcp.rs` ; un test vérifie que chaque outil y est.
- Au-dessus du fil, une ligne par agent au travail : ce qu'il fait, l'étape de
  son plan, depuis quand, dans quel canal, et les messages qu'il lira à la fin
  de son tour. Le démarrage et les erreurs y sont écrits en toutes lettres.
- Claude Code reçoit `CLAUDE_CODE_THINKING_DISPLAY=summarized` : sans cette
  variable, son adaptateur n'envoie aucune réflexion et l'agent semble figé.

## Lire le fil

- Mise en forme (`web/src/markdown.ts`, un arbre de données, jamais du HTML) :
  titres, listes imbriquées et numérotées, cases à cocher, tableaux, citations,
  filets, blocs de code, gras, italique, barré, liens http(s). Un tableau ou un
  code large défile dans sa place.
- Un lien vers un fichier du projet (`[main](src/main.rs:12)`, `#L3-L9`, ou
  `/projet/…` vu du conteneur) l'ouvre dans la carte Code, à ces lignes. Une
  autre adresse reste du texte.
- « Copier » : le message entier (son Markdown), ou un seul bloc de code.
- Remonter le fil le laisse en place ; « Derniers messages » y ramène. Le jour
  s'écrit entre deux messages quand il change.
- L'interface reçoit les 200 derniers messages. « Messages plus anciens », en
  tête, charge les précédents. Un vieux message trouvé par la recherche, ou cité
  par une notification, s'ouvre à sa place avec ses voisins, quel que soit son
  âge ; « La suite de ces messages » comble ce qui le sépare des derniers. Ce
  qu'on lit ne bouge pas ; recharger la page revient aux derniers.
  `GET /api/projects/{id}/fil` avec un seul de `autour`, `avant`, `apres` (l'id
  d'un message) ou `canal` (sa fin) rend `{ canal, messages, avant, apres }` :
  50 messages au plus (51 autour), `avant` : il y en a de plus anciens, `apres` :
  l'id du suivant ou `null`.
- Le message en cours est gardé par le navigateur jusqu'à son envoi. Flèche haut
  dans un champ vide reprend les messages déjà envoyés ; un texte commencé ne se
  remplace jamais.

## Travailler ensemble

- **Retour au demandeur** : dans le fil, la réponse d'un agent sollicité par un
  autre revient à celui-ci, mentionné ou non. Cette réponse n'est pas une
  nouvelle demande : y répondre ne relance personne, sauf mention. Ces retours
  comptent dans `relayLimit`.
- **Rattrapage** : avant les messages remis, un agent reçoit ce qui s'est dit
  dans le canal sans lui (12 messages au plus, 800 caractères chacun). Rien
  d'antérieur à un `/vider` ou à un résumé de passation n'est redonné.
- **Équipe** : si les agents du projet changent, sa session l'apprend au tour
  suivant. `lister_agents` dit qui est « au travail » ou « libre ».
- **Consigne** (`chat/ensemble.rs`) : annoncer, signaler chaque étape, proposer
  des options quand un choix compte, se partager le travail, se relire. Elle est
  redonnée après un compactage du harness, qui a pu la perdre.
- **Autorisations** : voir [securite.md](securite.md), « Outils de Binome ».

Faux harness : `raconte` joue un tour en plusieurs étapes (`lentement` : avec des
pauses), `permission:<outil>` demande l'accord pour cet outil.

## La consigne des agents

Binome donne à chaque agent un texte qui dit comment travailler : prévenir
pendant le travail, se servir du canevas, travailler dans le vrai canevas sans
fabriquer de banc qui l'imite, essayer chaque carte en place, partir des modèles
et des échanges standard, se partager le travail. Le texte livré est
`crates/binome-store/src/consigne.md`, servi par `GET /api/consigne-agents`.

L'humain le récrit dans les réglages (« Consigne des agents », `agentGuidance`),
pour l'application ; vide, c'est le texte de Binome. Un projet, puis un agent,
**ajoutent** la leur à la suite. Une consigne qui reprend déjà tout ce qui la
précède (une copie retouchée d'avant cette règle) la remplace, pour ne rien dire
deux fois. `{humain}` y devient le nom
de l'humain. Changé pendant une session, il est redonné à l'agent avec le
message suivant. Ce que sont les outils n'est pas dans ce texte : un humain qui
le récrit ne peut pas les faire oublier.
