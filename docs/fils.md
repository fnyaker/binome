# Fils

Un **fil** est un travail avec son contexte : ses messages, et une session à lui
pour chaque agent qui y travaille. Un **agent** est l'ensemble harness, modèle et
effort. Une **instance** est un agent dans un fil. Tout agent, celui par défaut
compris, travaille dans plusieurs fils à la fois sans les mélanger.

Le fil principal (`fil`) existe toujours. Les autres sont les canaux du protocole
(`Channel`) : ceux que l'humain ouvre, ceux des flux et des tournois, et ceux que
les agents ouvrent pour confier un travail.

Chaque fil autre que le principal a son dossier de fichiers, réuni au projet à
chaque tour : voir [partage-fils.md](partage-fils.md).

## 1. Ouvrir, ranger, rouvrir

- **Un agent** ouvre un fil avec `ouvrir_fil`, sans demander la permission. Il y
  met un autre agent, ou lui-même, et une mission. La réponse lui revient dans
  le fil d'où il l'a ouvert : il n'a pas à l'attendre.
- **L'humain** en ouvre un avec le « + » de la conversation ou de la barre
  latérale : il choisit les agents, et au besoin un rôle, un effort et un
  dossier de travail (message `openChannel { members, name?, settings? }`). Une observation peut aussi en ouvrir un
  (action `fil`, voir [notifier.md](notifier.md)).
- **Ranger.** Un agent appelle `fermer_fil`. L'humain coche « Fermer le fil » au
  bout de son nom (`closeChannel { channel, closed: true }`). Les fils ouverts depuis ce fil sont rangés avec
  lui. Ce qui y tourne s'arrête : les tours, les sessions, les demandes
  d'autorisation en attente, les recettes et le dossier du fil. Les messages
  restent.
- **Rouvrir.** Il suffit d'écrire dans le fil. L'humain a aussi
  « Rouvrir », au-dessus de la saisie (`closed: false`). Seul ce fil se rouvre, pas ceux rangés avec lui.
- Un agent ne range ni le fil principal, ni le fil où il travaille, ni un fil
  d'où ce dernier est parti.

### Dans l'interface

La section « Fils » de la barre latérale les montre tous : chacun sous celui d'où
un agent l'a ouvert, avec ce qui s'y fait, une pastille (au travail, en attente
d'un accord, arrêté sur une erreur) et ses messages non lus. Ceux des flux et des
tournois, puis les fermés, se déplient en bas. Sur téléphone, le nom du fil
affiché ouvre la même liste.

La pastille de la conversation repliée ne compte que le fil principal et ceux de
l'humain : ce qu'un agent dit dans un fil qu'un autre a ouvert revient déjà à
celui-ci. Un message qui s'écrit ne compte qu'une fois fini.

« Tout arrêter », dans le fil principal, arrête les agents partout ; dans un
autre fil, « Arrêter » n'arrête que ceux qui y travaillent. La jauge de contexte
d'un agent et ses résumés suivent le fil affiché, s'il y travaille.

## 2. Les outils des agents

| Outil | Arguments | Effet |
| --- | --- | --- |
| `ouvrir_fil` | `agents`, `mission`, `nom?`, `effort?`, `role?`, `copie?` | ouvre un fil et y publie la mission |
| `fermer_fil` | `fil` (nom ou id) | range un fil et ceux ouverts de là |
| `lire_fil` | `fil`, `nombre?` (20 par défaut, 100 au plus) | les derniers messages |
| `lister_fils` | aucun | le principal, les fils non rangés qu'il a ouverts ou où il travaille, « au travail » ou « au repos » |
| `lister_agents` | aucun | chaque agent, son prix et ses limites |
| `ecrire` | `fil`, `texte` | publie dans un fil |

Un agent ne lit, n'écrit et ne range que le fil principal, les fils où il
travaille et ceux qu'il a ouverts.

Arguments de `ouvrir_fil` :

- `agents` : des noms d'agents du projet. « moi » désigne l'appelant.
- `mission` : ce qu'il faut faire. Ceux qui la reçoivent ne voient rien d'autre
  de la conversation d'où elle vient.
- `nom` : 64 caractères au plus. Sans lui, le fil porte les noms de l'agent qui
  l'ouvre et de ceux qui y travaillent.
- `effort` : l'effort de réflexion dans ce fil. Sans lui, celui de l'agent.
- `role` : le rôle à tenir dans ce fil (voir [roles.md](roles.md)). Un agent en
  lecture seule ne peut pas recevoir un rôle qui écrit.
- `copie` : `true`, travailler dans une copie des fichiers (voir
  [copies.md](copies.md)) ; `false`, sans copie ; absent, comme l'agent.

La réponse donne le nom et l'id du fil, puis le prix de chaque agent choisi.

## 3. Les prix

`lister_agents` dit ce que coûte chaque agent avant qu'on lui confie un travail,
et `ouvrir_fil` le redit pour ceux qu'il a choisis :

- « environ 0,50 $ la tâche moyenne » ;
- « , 0,2 fois le tien », pour un autre agent que l'appelant ;
- « , plus cher au-delà de … jetons de contexte », quand le tarif a un palier ;
- « gratuit (modèle de ce PC) », ou « prix inconnu ».

La tâche moyenne et les tarifs sont décrits dans [couts.md](couts.md) § 4.

`lister_agents` ajoute pour chaque agent dans combien de fils il travaille à la
fois, et l'effort permis ou conseillé. Il donne aussi les rôles disponibles.

## 4. Les limites

**Instances.** Un agent a un tour en cours dans un nombre limité de fils, le
principal compris. C'est le champ `maxInstances` de l'agent (« Travaux en
parallèle » dans les réglages du projet) : 4 sans réglage, 1 pour un modèle que
sert le PC, et jamais 0. Au-delà, le fil attend : « En
attente : « Critique » travaille déjà dans 1 fil, son maximum. » Quand un tour
finit, ceux à qui l'humain a écrit passent d'abord, puis les autres dans leur
ordre d'arrivée. « Arrêter » retire aussi un fil de l'attente.

**Effort.** Le champ `efforts` de l'agent (`{ min?, max?, strict }`) borne
l'effort qu'on peut demander avec `ouvrir_fil`. Avec `strict`, un effort hors de
la plage est refusé. Sinon, le fil s'ouvre et la réponse rappelle l'effort
conseillé. Un effort que le harness n'annonce pas est refusé, quand il en
annonce.

**Beaucoup de fils.** Tous les 20 fils ouverts par les agents depuis le dernier
message de l'humain, un message le dit dans le fil principal. Rien n'est arrêté.

**Relais entre agents.** Le réglage `relayLimit` (8 par défaut) compte, **fil
par fil**, les messages d'agents remis à d'autres agents depuis le dernier
message de l'humain. Arrivé à la limite dans un fil, plus rien ne s'y relaie, et
un message le dit une fois. Les autres fils continuent. Un message de l'humain,
dans n'importe quel fil, remet tous les compteurs à zéro.

**Repos.** La session d'un fil autre que le principal se ferme après une
demi-heure sans travail, pour rendre sa mémoire. Elle reste ouverte tant qu'un
terminal s'en sert. Au message suivant, une session neuve reçoit ce qui s'est
dit dans le fil. L'humain peut aussi repartir d'un ancien message dans un nouveau
fil : voir [conduire.md](conduire.md).

## 5. Ce qui est à l'instance, ce qui est à l'agent

| À l'instance (agent, fil) | À l'agent |
| --- | --- |
| session, contexte, compactage | harness, modèle, rôle et effort (un fil peut changer les deux derniers) |
| file de messages, état, autorisations demandées | autorisations déjà accordées, droits |
| copie de travail, fichiers réservés | pause, budget, dépense |
| modèle de secours en service | |
| adresse et jeton des outils MCP | |

`Instance` (`chat/instance.rs`) porte les deux ids. Hors du fil principal, ce qui
se range par un seul mot (copies, réservations, exécutions, navigateur,
observations) prend la clé `agent@fil`. Dans le principal, c'est l'id de l'agent
seul. Dans le protocole, `thread` accompagne `agentId` quand l'état, la demande
ou le contexte ne sont pas ceux du fil principal. Absent, c'est lui.

## 6. Qui reçoit quoi

- Un fil a des **membres**, qui y travaillent, et un **parent** : le fil d'où un
  agent l'a ouvert. Cet agent le suit de là : les réponses lui reviennent dans le
  fil d'où il les a demandées. Un fil ouvert par l'humain n'a pas de parent.
- Un message va à tous ceux qui suivent le fil, sauf à l'instance qui l'écrit.
- Un agent qui écrit dans un fil depuis un autre ne s'y réveille lui-même que
  s'il l'a ouvert, s'il se nomme ou s'il y est seul.
- `ChatMessage.thread` dit d'où l'auteur a écrit, quand ce n'est pas du fil du
  message.

« Arrêter » dans un fil n'arrête que ses instances (`Stop.thread`). Sans fil, il
arrête toutes celles de l'agent.

## 7. Dans la base

Deux tables à côté des messages et des canaux (`binome-store/src/fils.rs`) :
`message_threads` (le fil d'où un message a été écrit) et `channel_details` (en
JSON : parent, réglages du fil, rangé ou non). Un projet d'avant les fils s'ouvre
sans conversion, et ses canaux n'ont ni parent ni réglage.
