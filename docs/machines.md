# Machines et demande de conteneur

Tout ce que lance un projet passe par la même demande : fil d'agent, back-end
d'une carte, bureau, service, recette, terminal, outil du moteur. Le serveur
choisit la machine, compte les places et tient la file. La crate
`binome-machines` décide et ne lance rien.

## 1. La demande

```json
{
  "projet": "…",
  "agent": "…",
  "genre": "fil",
  "image": "docker.io/library/debian:13",
  "commande": ["sh"],
  "machine": "auto",
  "besoins": { "coeurs": 2, "memoire_mo": 2048, "gpu": false },
  "maximum": { "coeurs": 4, "memoire_mo": 4096 },
  "reseau": "aucun",
  "vie": "tour"
}
```

| Clé | Valeurs | Absente |
| --- | --- | --- |
| `agent` | l'agent qui y travaille, pour compter ses instances | aucun |
| `genre` | `fil`, `carte`, `bureau`, `service`, `recette`, `terminal`, `outil` | refusée |
| `commande` | le programme et ses arguments | celui de l'image |
| `machine` | `auto`, `prefere:<nom>`, `seulement:<nom>` | `auto` |
| `besoins` | ce qui est réservé : cœurs (au millième), mémoire en Mo, carte graphique | l'usage courant du genre |
| `maximum` | ce que le conteneur ne dépasse jamais : `coeurs`, `memoire_mo` | pas de limite |
| `reseau` | `aucun`, `filtre`, `illimite` | `aucun` |
| `vie` | `tour`, `vue`, `ouverte`, `toujours` | refusée |

Une clé inconnue est refusée. Un genre ne donne aucun droit : les règles
d'isolation ([conteneurs.md](conteneurs.md), [securite.md](securite.md)) sont
les mêmes pour tous.

## 2. Le choix de la machine

- `auto` : le serveur s'il a la place, sinon la machine qui a le plus de mémoire
  libre.
- `prefere:<nom>` : cette machine si elle peut tout de suite, sinon comme `auto`.
- `seulement:<nom>` : elle seule. Éteinte, la demande attend son retour.

Une machine dit ce qu'elle offre : cœurs, mémoire, carte graphique, plafond par
genre (`0` : aucun), et les projets qu'elle accepte (tous, sauf liste).

### Pour un agent

« Machine », sur la fiche d'un agent et sur celle d'un harness (`machine`, avec
ces mêmes valeurs), dit où il travaille. Un agent suit son harness tant qu'il
n'a pas son propre choix : on réserve ainsi un harness à un ordinateur. Le choix
ne se montre qu'à partir de deux machines.

Quand la seule machine d'un agent est éteinte :

- il passe au premier de ses [modèles de secours](pannes.md) dont la machine
  n'est pas éteinte, le fil le dit, et il reprend son modèle au premier message
  qui suit le retour de la machine ;
- sans un tel modèle, il attend la machine, et son état dit laquelle. Rien ne
  part ailleurs sans que l'humain l'ait choisi.

Un modèle de secours travaille là où son harness travaille : la machine réglée
sur l'agent ne vaut que pour son propre modèle.

Limites : un agent « de préférence » sur une machine y retourne avec sa session
suivante, pas en cours de session ; un agent qui attend déjà garde la machine
qu'il attendait, même si le réglage change (l'arrêter, puis lui réécrire) ;
« Sur le PC, sans conteneur », seul le serveur peut servir. Les recettes et les
services partent de l'ordinateur de Binome.

## 3. Les limites

Réserver n'est pas plafonner. Un agent attend surtout son modèle : lui réserver
la moitié des cœurs, son maximum d'aujourd'hui, n'en laisserait tourner que deux.
Sans `besoins`, on réserve l'usage courant du genre, jamais plus que `maximum` :

| Genre | Cœurs | Mémoire |
| --- | --- | --- |
| `fil` | 0,5 | 1024 Mo |
| `carte` | 0,25 | 256 Mo |
| `bureau` | 1 | 1024 Mo |
| `service` | 0,25 | 512 Mo |
| `recette` | 1 | 1024 Mo |
| `terminal` | 0,1 | 256 Mo |
| `outil` | 0,25 | 256 Mo |

Ces nombres sont une estimation, à revoir avec des mesures.

Une place compte ses cœurs et sa mémoire sur sa machine. S'y ajoutent le plafond
par genre de la machine et les instances en parallèle d'un agent, comptées
sur toutes les machines.

Une place ne compte que pendant un travail. Entre deux tours, ou quand il attend
les fils qu'il a ouverts, un agent garde son conteneur et sa session, mais ne
réserve plus rien : cinquante agents au repos ne bloquent personne. Il reprend
sur la même machine, avant les demandes neuves. La mémoire d'un conteneur au
repos est réelle, mais pas comptée.

« Arrêter » vaut tout de suite pour un agent qui attend une place : il quitte la
file et redevient libre.

Baisser une limite n'arrête rien : ce qui tourne finit.

## 4. L'attente

Une demande qui n'entre pas attend, avec une raison à montrer (« pc » est
éteinte, « serveur » n'a plus que 500 Mo libres). Une demande qui n'entrerait sur
aucune machine est refusée tout de suite. La file est servie dans l'ordre, et une
demande trop grosse laisse passer les suivantes : elle peut donc attendre
longtemps si de petites arrivent sans cesse.

## 5. Éteindre une machine

`Parc::eteindre` replace ce qui y tournait, dans l'ordre d'arrivée et avant ce
qui attendait déjà. Il rend, pour chacun, sa nouvelle machine ou la raison de
son attente. Arrêter, copier les fichiers et relancer reste au moteur.

## 6. Dans le moteur

`binome-agents/src/places.rs` attend et rend les places : `Places::prendre` donne
une `Place`, rendue quand on la lâche, avec la session ou l'exécution qu'elle
sert. `RunOptions::demande` tire la demande des options de lancement. Un agent prend sa
place avant de préparer son image, car c'est la machine qui la fournit. Un agent dont
la place est sur un PC y part par `chat/ailleurs.rs`
([conteneurs-distants.md](conteneurs-distants.md)). Tout le reste demande le
serveur : seul un agent sait travailler ailleurs.

| Lancement | Genre |
| --- | --- |
| agent, étape « modèle » d'un flux | `fil` |
| recette, terminal du projet, compilation Rust, script d'une image | `recette` |
| recette qui sert une application | `service` |
| application à fenêtre | `bureau` |
| services Compose | `service`, une place pour tout le fichier |

Git, les serveurs de langage et la conversion de documents ne prennent pas de
place : courts et sans réseau, ils ne doivent jamais faire attendre l'écran.

Le serveur est toujours là. Un PC relié s'y ajoute quand il accepte des projets,
reste « éteinte » quand il part, et disparaît quand on le retire
(`machines.rs`). Deux réglages de l'application disent ce que le serveur offre à
tous les projets ensemble :

| Réglage | Automatique | Autres valeurs |
| --- | --- | --- |
| `machineCores` | le double des cœurs de l'ordinateur | `"none"` (n'attend jamais), ou un nombre à partir de 1 |
| `machineMemory` | toute la mémoire, 2048 Mo au moins | `"none"`, ou des Mo à partir de 1024 |

Les changer sert aussitôt ce qui attend. Un agent qui attend le montre à côté de
son nom ; une recette, dans son journal.
