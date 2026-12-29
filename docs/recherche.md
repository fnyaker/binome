# Recherche sur le web

Une question, plusieurs agents qui cherchent sur le web, un autre qui recoupe, et
une carte qui garde la réponse avec ses sources.

## 1. Pour l'humain

La carte se pose par « Lancer une recherche sur le web » dans la palette, ou par
« + Modèle », « Recherche ». Elle garde une recherche.

- **La question**, puis la façon de chercher :
  - **Approfondie** : un agent découpe la question en trois pistes, trois
    chercheurs les suivent en même temps, un quatrième rouvre les pages les plus
    importantes et cherche une source indépendante, un dernier écrit la réponse.
    Six passages d'agent, plusieurs minutes.
  - **Rapide** : un seul chercheur, sans recoupement.
- **En route** : la carte montre où en est chaque agent et ce qu'il cherche. Une
  demande d'accord s'y répond, comme dans le fil. « Arrêter » arrête tout.
- **Le rapport** : la réponse, le détail, ce qui reste incertain, la confiance, et
  les sources. Un numéro ouvre la page citée. « Recoupée » : une autre source
  indépendante dit la même chose, d'après l'agent qui a recoupé.
- « Nouvelle recherche » reprend la question. Le rapport reste tant que la
  suivante n'est pas partie.

Une piste qui échoue n'arrête pas les autres. Si le recoupement échoue, la réponse
vient quand même et le dit. Si aucune piste n'aboutit, la carte dit pourquoi.

## 2. Pour l'agent

- Le flux « Recherche approfondie », une fois ajouté au projet, est ouvert aux
  agents et à la commande `/recherche-approfondie`. Sans `carte`, il en pose une.
- Un agent propose une recherche : il crée la carte, puis écrit
  `recherche:demande` (`{ question, rapide }`) dans son état. L'humain la lance.
- Il lit la réponse avec `lire_carte`.

## 3. Lire le web sans demander

Un chercheur se sert de l'outil de recherche de son programme s'il en a un (Claude
Code par exemple), sinon du navigateur de Binome. Sans rien cocher, il suit les
règles habituelles ([securite.md](securite.md) § 6) : chaque nouveau site peut se
demander.

« Lire le web sans me demander », éteint par défaut, vaut pour **une** recherche :

- ses chercheurs, et eux seuls, cherchent (`WebSearch`), lisent une page publique
  (`WebFetch`), ouvrent un site dans le navigateur ou le joignent depuis leur
  conteneur sans carte d'accord. Le journal d'audit note chaque accès ;
- le PC, le réseau local et les domaines bloqués restent fermés ou demandés ; un
  navigateur coupé (`off`) le reste ;
- l'accord part avec l'agent. Il ne passe ni à un flux rejoué, ni à un sous-flux.
  Une carte écrite par un agent ne peut pas le donner.

**Le risque** : un chercheur lit le projet et le web. Une page piégée peut lui
faire envoyer ailleurs ce qu'il a lu. Sa consigne le lui interdit, et son rôle est
en lecture seule, mais ce ne sont pas des barrières. Pour un projet sensible, ne
pas cocher la case.

## 4. Le flux et la carte

Le flux livré (`binome-flux/livres/recherche-approfondie.json`) s'ajoute au projet
et se change comme un autre ; celui du projet passe alors devant. Champs :
`question`, `rapide`, `carte`. Deux réglages d'étape sont nés avec lui
([flux.md](flux.md) § 2) : `role`, sur un agent, et `modele`, sur `afficher`.

État de la carte (manifeste `recherche: true`) :

| Clé | Contenu |
| --- | --- |
| `recherche:demande` | `question`, `rapide` |
| `recherche:plan` | `comprise`, `piste_1` à `piste_3` |
| `recherche:rapport` | `reponse`, `rapport` (Markdown, `[1]` cite la première source), `sources` (`titre`, `url`, `date`, `verifiee`), `limites`, `confiance` |
| `execution` | l'exécution du flux qui la remplit |

L'interface ne croit pas ce qui vient du web : une adresse qui n'est pas http ou
https ne s'ouvre pas, une source illisible garde son rang.

`POST /api/projects/{id}/cartes/{carte}/flux` prend `web: true` pour l'accord du
§ 3, lu seulement d'une carte `recherche`.

## 5. Limites

- La qualité dépend du modèle et de son outil de recherche. « Recoupée » et la
  confiance sont l'avis des agents, pas une preuve.
- Essayé avec le faux harness seulement, pas encore avec un vrai compte.
- `WebSearch` et `WebFetch` sont les noms de Claude Code. Un autre programme peut
  demander autrement : la carte d'accord paraît alors.
- Les moteurs de recherche refusent parfois un navigateur piloté.
