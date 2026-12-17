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
  dont le harness est désactivé/introuvable : message système d'erreur.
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
- Chaque message remis est présenté ainsi : `[fil] {auteur} : {texte}`.

## Sessions ACP (crate binome-agents, module `session`)

- Un processus de harness **par agent**, lancé au premier message qu'il reçoit
  (commande ACP du harness détecté), `cwd` = `<données>/<projet>/espace-agents/`
  (créé vide).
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
  « auth ») → état `needsAuth` avec détail.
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

Moteur → clients (diffusés à tous les onglets du projet) :

- `{ type: "history", messages: ChatMessage[], agents: { agentId, state, detail }[], permissions: Permission[] }`
  envoyé juste après `welcome` (200 derniers messages).
- `{ type: "message", message: ChatMessage }` : nouveau message ou remplacement
  complet (même id).
- `{ type: "chunk", messageId, kind: "text" | "thought", text }` : à ajouter.
- `{ type: "activity", messageId, activity: Activity }` : remplace l'activité de
  même id (ou l'ajoute).
- `{ type: "agentState", agentId, state: AgentState, detail: string | null }`
- `{ type: "permission", requestId, agentId, messageId, title, options: PermissionOption[] }`
- `{ type: "permissionDone", requestId }`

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
