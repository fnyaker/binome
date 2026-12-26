# Contexte, compactage et résumé de passation (chantier 2)

Chaque agent affiche le contexte qu'il utilise, et Binome le compacte de
lui-même au seuil choisi. Avant chaque compactage, l'agent écrit un **résumé de
passation** structuré (décisions, état, fichiers, suite), gardé au journal du
projet et relisible dans l'interface.

## Mesure

Le contexte d'un agent est celui de sa session ACP en cours. Il est mesuré en
jetons :

- le harness envoie la notification `session/update` `usage_update`
  (`used`, `size`, `cost` facultatif ; ACP, stabilisée en 2026) : Binome prend
  `used` et `size` tels quels, à chaque notification reçue pendant un tour ;
- sinon, Binome **estime** : la longueur de tout ce que la session a reçu
  (prompts envoyés) et écrit (réponse et réflexion), à **4 caractères par
  jeton**, arrondi au-dessus. L'interface et `/contexte` disent alors
  « estimation ».

Une session neuve repart de zéro. Après un compactage par le harness, la
mesure repart de l'estimation du résumé, jusqu'au prochain `usage_update`.
Une session fermée sans compactage (arrêt d'urgence, projet archivé, agent
retiré, harness ou modèle changé dans les réglages) vide la jauge et les
commandes du harness (`context: null`, `commands: []`) ; un résumé de passation
en attente est alors abandonné (il reste au journal).

Le **contexte max** effectif est le plus petit de celui qui est réglé et du
`size` annoncé par le harness (un modèle local lancé avec une fenêtre plus
petite que celle qu'il annonce). Ni l'un ni l'autre : contexte max inconnu, pas
de compactage automatique.

## Réglages

Deux réglages, tout en jetons et en pour cent, suivent l'héritage à trois
niveaux de [securite.md](securite.md) § 1 :

| Réglage (clé JSON) | Application (défaut) | Projet | Agent |
| --- | --- | --- | --- |
| Contexte max (`contextMax`, jetons) | par modèle, dans les Réglages, « Agents et modèles » ; absent : le `size` annoncé | oui | oui |
| Compacter à (`compactAt`, % du contexte max) | par modèle, **80** par défaut ; `0` : jamais automatiquement | oui | oui |

Au niveau de l'application, la valeur est **par modèle** :
`harnesses.<harness>.models.<modèle> = { contextMax?, compactAt? }` dans
`reglages.json`. Le modèle d'un agent est celui de sa session (le modèle
choisi, ou celui que le harness a par défaut). Le projet et l'agent les
remplacent pour tous les modèles (`contextMax`, `compactAt` à plat dans
`project.json`, comme les autres réglages hérités).

Bornes, vérifiées à l'enregistrement : `contextMax` entre 1 000 et
100 000 000 jetons ; `compactAt` vaut 0 ou est entre 10 et 100. Un changement
ne relance pas la session : il vaut dès la fin du tour suivant.

Le défaut livré (compacter à 80 %) est le plus sûr : un contexte plein fait
échouer le tour ou oublier le début du travail sans résumé.

## Compactage

Il a lieu **entre deux tours**, jamais pendant : à la fin d'un tour, si le
contexte utilisé atteint `compactAt` % du contexte max (compactage
automatique), ou à la demande (`/compacter`). Les messages arrivés entre-temps
attendent la fin du compactage. Le premier tour qui suit un compactage (ou
qui ouvre une session avec un résumé) n'en déclenche jamais : un résumé qui
dépasse à lui seul le seuil ne fait pas compacter à chaque tour. Il se fait en
deux temps :

1. **Résumé de passation.** Binome envoie à l'agent une consigne fixe :
   « Binome va compacter ton contexte. Écris ton résumé de passation, pour
   toi-même dans une session neuve, sous quatre titres : Décisions (ce qui a
   été décidé et pourquoi), État (où en est le travail), Fichiers (ceux que tu
   as touchés ou qu'il faudra relire), Suite (les prochaines étapes). Sois bref
   et précis, n'écris rien d'autre et ne mentionne personne. » La réponse n'est
   pas publiée dans le fil (elle ne réveille personne) : elle est rangée au
   journal (table `handoffs`), secrets masqués. Un tour de résumé qui échoue
   ou qui est arrêté annule le compactage (message système).
2. **Compactage**, dans cet ordre :
   - le harness annonce une commande `compact` dans `available_commands_update`
     (Claude Code le fait) : Binome lui envoie le prompt `/compact` ;
   - sinon, Binome ferme la session ; la session neuve, ouverte au prochain
     message, reçoit la consigne du premier tour suivie de « Résumé de
     passation de ta session précédente : » et du résumé.

Un message système dit ce qui s'est passé : « Contexte de « Assistant »
compacté (seuil de 80 % atteint) par son harness (/compact). Résumé de
passation enregistré. » ou « … par Binome : session neuve au prochain
message, avec le résumé de passation. »

Le harness peut aussi compacter seul (notification `compaction_update`,
`compactionId`, `status` `in_progress` | `completed` | `failed` |
`cancelled`, `summary` facultatif, complété par `compaction_summary_chunk`).
Binome annonce la capacité au harness (`clientCapabilities.session.compaction
= {}`) et :

- pendant le tour, l'affiche comme une activité « Compactage du contexte par
  le harness » (en cours, terminé, échec) ;
- une fois `completed`, publie « Le harness de « Assistant » a compacté son
  contexte. », range le `summary` reçu comme résumé de passation (origine :
  harness) et repart de l'estimation.

## Commandes du fil

Dans le champ du fil, un message qui commence par une commande (une mention
peut la précéder ou la suivre) n'est pas remis comme un message : il est
publié tel quel, puis exécuté pour les agents visés — ceux qu'il mentionne,
`@tous`, sinon l'agent par défaut dans le fil (les membres dans un canal
privé).

| Commande | Effet |
| --- | --- |
| `/compacter` | compactage comme ci-dessus, tout de suite ou à la fin du tour en cours |
| `/vider` | ferme la session sans résumé : la suivante repart de la consigne |
| `/contexte` | message système : utilisé / max, pour cent, mesure ou estimation, seuil, commandes du harness |
| `/arreter` | comme le bouton Stop : le tour en cours s'arrête, la file se vide |

Un agent sans session ouverte n'a rien à compacter ni à vider : un message
système le dit. Toute autre commande `/nom …` que le harness d'un agent visé
annonce (`available_commands_update` : `name`, `description`, `input.hint`)
lui est envoyée telle quelle, mentions retirées, en prompt (c'est ainsi
qu'ACP lance une commande), si c'est le seul message du tour et qu'il vient de
l'humain : un agent qui écrit `/compact` à un autre lui envoie un message
ordinaire. Le champ propose en complétion, après `/`, les
commandes de Binome puis celles des harness des agents visés.

## Journal des résumés

Table `handoffs` du `journal.sqlite` du projet : `id`, `agent_id`,
`agent_name`, `at`, `reason` (`threshold` | `command` | `harness`), `way`
(`harness` : `/compact` ou compactage du harness ; `session` : session neuve),
`used`, `max` (jetons au moment du compactage, `max` absent s'il est inconnu)
et `text`. `GET /api/projects/{id}/handoffs?agent=<id>&limit=<n>` les rend, le
plus récent d'abord (50 par défaut, 500 au plus).

## Protocole WebSocket (ajouts)

```ts
type AgentContext = { used: number; max: number | null; compactAt: number; estimated: boolean };
type HarnessCommand = { name: string; description: string; hint: string | null };
```

- `history.agents[]` gagne `context: AgentContext | null` (aucune session :
  `null`) et `commands: HarnessCommand[]`.
- `{ type: "context", agentId, context: AgentContext | null }` : après chaque
  tour, compactage ou `/vider`.
- `{ type: "commands", agentId, commands: HarnessCommand[] }` : les commandes
  annoncées par le harness ont changé.

## Interface

- Barre latérale, « Agents du projet » : une jauge par agent, utilisé / max en
  chiffres (police mono), barre remplie en proportion ; au-delà du seuil, la
  barre prend l'accent ; « ≈ » devant une estimation. Un clic ouvre
  « Contexte de … » : le détail, les boutons « Compacter » et « Vider » (qui demande un second appui), et les
  résumés de passation de l'agent, à relire.
- Réglages, rubrique « Agents et modèles » : dans la fiche de chaque harness,
  « Contexte de chaque modèle », une ligne par modèle proposé, colonnes « Contexte max » (vide : annoncé par le harness) et
  « Compacter à » (vide : 80 %).
- Réglages du projet : « Contexte max » et « Compacter à » dans la fiche de
  chaque agent (vide : hérité, la valeur héritée en indication), et les deux
  réglages au niveau du projet dans « Comportement ».

## Faux harness (ajouts)

- Annonce la commande `compact` (« Compacte le contexte ») juste après
  `session/new`, sauf avec `--sans-compact`.
- `usage:<used>/<size>` : envoie `usage_update` et répond `Usage : used/size`.
- Le prompt `/compact` : `compaction_update` `in_progress`, un
  `compaction_summary_chunk`, `completed`, puis `usage_update` à 1 000 jetons
  (même `size` que le dernier annoncé, 200 000 sinon) et la réponse
  « Contexte compacté. ».
- La consigne du résumé de passation (« résumé de passation ») : répond
  « Décisions : aucune. État : {dernier message reçu}. Fichiers : aucun.
  Suite : continuer. ».
- `compacte-seul` : compacte seul pendant le tour (`in_progress`, puis
  `completed` avec le résumé « Résumé du harness. »), puis répond comme
  d'habitude.

## Tests

| Niveau | Ce qui est vérifié |
| --- | --- |
| Unitaires (`binome-store`) | réglages par modèle, héritage et bornes ; table `handoffs` |
| Unitaires (`binome-agents`, `session`) | `usage_update`, `available_commands_update`, `compaction_update` et morceaux de résumé, capacité annoncée, modèle de la session |
| Unitaires (`binome-server`, `chat::contexte`) | estimation, contexte max effectif, seuil, analyse des commandes, textes |
| Conversation (`tests/chat/contexte.rs`) | mesure lue ou estimée, compactage au seuil par `/compact` et par session neuve, reprise du fil avec le résumé, `/compacter`, `/vider`, `/contexte`, `/arreter`, commande du harness (de l'humain seulement), compactage par le harness seul, jauge vidée à la fermeture de la session, `GET …/handoffs` |
| Front (`web/src/contexte.ts`) | jauge, complétion des commandes, héritage des deux réglages |
| Navigateur (`e2e/contexte.spec.ts`) | la jauge suit `usage:`, la complétion propose `/compacter` et `/compact`, `/compacter` fait redescendre la jauge, le résumé se relit, le seuil franchi compacte tout seul |

## Instantanés

Un instantané est un résumé de passation que l'humain demande, sans rien
compacter : l'agent l'écrit entre deux tours, et sa session continue. Le bouton
est dans le détail du contexte de l'agent.

De chaque résumé gardé, instantané ou compactage, on peut :

- **repartir** : l'agent oublie la suite et reprend de là, dans une session neuve ;
- **faire un nouvel agent** : même modèle, même rôle, mêmes réglages, et ce
  résumé pour tout souvenir. Le premier continue de son côté.

Il faut attendre la fin du tour de l'agent pour le faire repartir. Le résumé est
donné au prochain message ; s'il n'y en a pas eu avant que Binome s'arrête, il
faut redemander.

C'est un résumé, pas la session elle-même : les harness ne savent pas tous en
rouvrir une, et aucun n'en ouvre deux à partir de la même.

`POST /api/projects/{id}/agents/{agent}/instantane` et
`POST /api/projects/{id}/handoffs/{passation}/repartir` `{ "nouveau": bool }`
(`chat/instantanes.rs`).
