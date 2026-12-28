# Fils

Un **fil** est un travail avec son contexte : ses messages, et une session à lui
pour chaque agent qui y travaille. Un **agent** est l'ensemble harness, modèle et
effort ; une **instance** est un agent dans un fil. Un même agent, celui par
défaut compris, travaille dans plusieurs fils à la fois sans les mélanger.

Le fil principal (`fil`) existe toujours. Les autres sont les canaux du protocole
(`Channel`) : ceux que l'humain ouvre, ceux des flux et des tournois, et ceux que
les agents ouvrent pour confier un travail.

## Ce qui est à l'instance, ce qui est à l'agent

| À l'instance (agent, fil) | À l'agent |
|---|---|
| session, contexte, compactage | harness, modèle, effort, rôle |
| file de messages, état, autorisations demandées | autorisations déjà accordées, droits |
| copie de travail, fichiers réservés | pause, budget, dépense |
| modèle de secours en service | |
| adresse et jeton des outils MCP | |

`Instance` (`chat/instance.rs`) porte les deux ids. Hors du fil principal, ce qui
se range par un seul mot (copies, réservations, exécutions, navigateur,
observations) prend la clé `agent@fil` ; dans le principal, l'id de l'agent seul,
comme avant. Dans le protocole, `thread` accompagne `agentId` quand l'état, la
demande ou le contexte ne sont pas ceux du fil principal ; absent, c'est lui.

## Qui reçoit quoi

- Un fil a des **membres**, qui y travaillent, et un **parent** : le fil d'où un
  agent l'a ouvert. Cet agent le suit de là : les réponses lui reviennent dans le
  fil d'où il les a demandées. Un fil ouvert par l'humain ou un flux n'a pas de
  parent.
- Un message va à tous ceux qui suivent le fil, sauf à l'instance qui l'écrit.
- Un agent qui écrit dans un fil depuis un autre ne s'y réveille lui-même que
  s'il l'a ouvert, s'il se nomme ou s'il y est seul.
- `ChatMessage.thread` dit d'où l'auteur a écrit, quand ce n'est pas du fil du
  message.
- Le garde-fou des relais compte tous les fils ensemble.

« Arrêter » dans un fil n'arrête que ses instances (`Stop.thread`) ; sans fil,
toutes celles de l'agent.

## Dans la base

Deux tables à côté des messages et des canaux (`binome-store/src/fils.rs`) :
`message_threads` et `channel_parents`. Un projet d'avant les fils s'ouvre sans
conversion, et ses canaux n'ont pas de parent.
