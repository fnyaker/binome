# Conversation vocale continue (chantier 22b)

L'humain parle, sans appuyer sur Entrée. Le bouton « Converser » du champ du fil
garde le micro ouvert : quand l'humain se tait, sa demande part à l'agent, qui
répond **en texte**, lu à voix haute si on le veut ([lecture.md](lecture.md)). La dictée dans le champ ([voix.md](voix.md)) reste à part.

## 1. Le trajet d'une phrase

1. La page ouvre le micro avec la réduction de bruit, l'annulation d'écho et le
   gain automatique du navigateur, et envoie le son brut (mono, 16 bits, 16 kHz
   si le navigateur le permet) au moteur par `/ws/voix/{projet}`.
2. Le moteur repère les phrases (`binome-voix::ecoute`). Le seuil suit le bruit
   de fond : un son continu, même fort, finit par compter comme du silence, et
   un choc bref ne fait pas une phrase.
3. Chaque phrase est transcrite sur le PC, dans l'ordre, et s'affiche. Une
   phrase où rien ne se reconnaît est du bruit : elle est oubliée. Une phrase
   dont la transcription **échoue** n'est pas du bruit : un avis le dit et la
   demande est retenue. Elle ne repart que si l'humain parle à nouveau (ce qu'il
   disait déjà ne compte pas) ou appuie sur « Envoyer maintenant ».
4. Après le silence réglé (`voicePause`), la demande est finie. Un condenseur,
   s'il est choisi, la réécrit (§ 3).
5. Après le délai d'annulation (`voiceDelay`), elle part. **Reprendre la parole
   pendant ce délai la rouvre** : rien n'est coupé, la suite s'ajoute.

L'horloge de tout cela est celle du son reçu : micro fermé, rien ne part, et les
tests n'attendent pas.

Si la connexion se coupe, ou si le micro se ferme sur une demande retenue faute
d'une phrase, le texte transcrit et pas encore parti revient dans le champ de
saisie, à la suite de ce qui y est déjà écrit, et un avis le dit. Il ne part pas
seul. Une phrase pas encore transcrite est perdue : l'avis demande de la redire.

Rien ne part sur Internet : la transcription et le condenseur sont sur le PC. Un
appareil associé ([acces-distant.md](acces-distant.md)) envoie son micro au PC ;
le révoquer coupe aussi cette connexion.

## 2. Ce qu'on peut dire

Une phrase qui se réduit à une de ces commandes agit tout de suite, sans modèle
(listes réglables, `voiceWords`) :

| Commande | Par défaut | Effet |
| --- | --- | --- |
| `stop` | « arrête », « arrête tout », « arrête-toi », « stop » | arrête les agents du projet, oublie la demande en cours |
| `wait` | « attends », « je continue », « une seconde » | garde la demande ouverte, sans limite ; marche aussi en fin de phrase |
| `cancel` | « annule », « annule ça », « oublie », « oublie ça » | oublie la demande en cours |

Leurs équivalents anglais (« stop it », « wait », « cancel »…, table dans
`crates/binome-voix/src/conversation.rs`) commandent aussi, sauf si la dictée est
réglée sur le français ; un mot retiré des réglages ne revient pas.

Le bouton « Annuler » oublie tout ce qui a été dit avant l'appui, même la phrase
en cours et celles qui ne sont pas encore transcrites ; « annule », dit à voix
haute, ne touche pas à ce qui le suit. « Envoyer maintenant » saute la pause, le
délai et le condenseur, mais attend la phrase en cours et les transcriptions :
la demande part entière, ou reste retenue si l'une échoue. « Fermer le
micro » envoie ce qui est déjà dit, sauf s'il y manque une phrase (§ 1).

## 3. Le condenseur

Un petit modèle d'un serveur local du PC (`voiceCondenser`, aucun par défaut)
retire tics, répétitions et faux départs. Il n'a ni outil ni mémoire, et sa
consigne lui interdit de répondre ou d'interpréter. Binome **vérifie** sa
réponse : si un nombre, un nom, une négation ou un doute a disparu, si elle est
plus longue que la demande, ou si elle n'arrive pas en 5 secondes, c'est le
texte exact qui part.

Le texte exact reste sous le message (« Dit à voix haute, texte exact ») et
l'agent peut le relire avec l'outil MCP `relire_dictee`. Il est gardé dans une
table à part du journal : le format des projets ne change pas.

Limite : un harness (Claude Code, Codex…) ne peut pas condenser, car on ne
pourrait pas garantir qu'il n'agit pas.

## 4. Pendant que l'agent travaille

Par défaut (`voiceBusy` : `wait`), la demande attend la fin de son tour, comme
un message écrit. Avec `interrupt`, elle l'arrête ; ce qui attendait déjà n'est
pas perdu. Dans les deux cas, l'agent sait que la demande a été dite et commence
un long travail par une ligne qui dit ce qu'il a compris.

**La voix n'approuve rien.** « Oui, autorise » est un message comme un autre :
la carte d'approbation attend un clic.

## 5. Noter sans exécuter

En mode « Noter », les phrases vont dans la carte Idées du projet (créée sur le
canevas principal si aucune n'existe), sans réveiller personne. On trie ensuite :
garder, plus tard, écarter. « Confier à l'agent » demande à l'agent d'ajouter
une idée gardée au plan ou au kanban, sans la réaliser.

## 6. Réglages

| Réglage (clé JSON) | Défaut | Projet | Valeurs |
| --- | --- | --- | --- |
| Silence qui finit une demande (`voicePause`) | 800 | oui | 300 à 10000 ms |
| Délai pour annuler (`voiceDelay`) | 500 | oui | 0 à 10000 ms |
| Condenseur (`voiceCondenser`) | aucun | oui | `<serveur local>/<modèle>` |
| Pendant le travail d'un agent (`voiceBusy`) | `wait` | oui | `wait`, `interrupt` |
| Sensibilité (`voiceSensitivity`) | `normal` | oui | `low`, `normal`, `high` |
| Lire les réponses à voix haute (`voiceReply`) | non | oui | `true`, `false` ; « Lire les réponses » le change pour la conversation ouverte |
| Phrases qui commandent (`voiceWords`) | § 2 | non | `{ stop, wait, cancel }` |

L'interface montre les deux délais en secondes ; le JSON les garde en
millisecondes.

La conversation demande la transcription par Binome (`voiceEngine` : `binome`)
et un modèle installé. Elle prend les réglages du moment où elle s'ouvre.

## 7. Le délai

Sous la conversation : le temps entre la fin de la phrase et le premier mot de
l'agent, étape par étape (transcrite, pause, condensée, envoyée). Avec les
réglages par défaut, le moteur envoie en 1,3 s ; le reste est le modèle de
l'agent.

## 8. Le protocole de `/ws/voix/{projet}`

La page dit d'abord `{ type: "bonjour", id, nom, canal, frequence, mode }`
(`mode` : `demander` ou `noter`), puis envoie le son en trames binaires, et
`{ type }` : `envoyer`, `annuler`, `mode`, `fin`, et `lecture` avec la phrase
que la page lit (ou `null`), pour écarter son écho. Le moteur répond `pret`,
`etat` (à chaque changement), `envoyee` ou `notee` (avec `etapes`, en ms depuis
la fin de la phrase), `arret`, `avis`, `erreur` (puis ferme) et `fini`.

## 9. Tests

`binome-voix` : découpage avec des bruits (souffle, ventilateur qui démarre,
chocs, voix faible), demandes, condenseur infidèle. `binome-server`
(`tests/chat/voix.rs`) : faux micro, faux moteur et faux serveur de modèles sur
le vrai serveur. Navigateur (`e2e/conversation-vocale.spec.ts`) : le micro
simulé de Chromium.

Non vérifié ici : une vraie voix dans un vrai bruit, Safari, et la qualité d'un
vrai petit modèle comme condenseur.
