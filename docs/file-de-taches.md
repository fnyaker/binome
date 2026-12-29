# File de tâches (chantier 16)

Une colonne de kanban peut donner ses tâches aux agents libres. L'humain remplit
la colonne ; chaque agent en prend une, la fait, la rend, et prend la suivante.

## 1. Pour l'humain

- « + Modèle », puis « File de tâches » : un kanban dont la colonne « À faire »
  est déjà une file. Dans tout kanban, « À l'arrivée d'une tâche » se règle, par
  colonne, sur « la donner à un agent libre ».
- La colonne peut demander un rôle ([roles.md](roles.md)) : seuls les agents qui
  l'ont reçoivent ses tâches. Une tâche ouverte peut en demander un autre. Si
  personne n'a ce rôle, le fil le dit une fois.
- Une tâche prise passe à la colonne suivante ; finie, à celle d'après. Si
  celle-là est aussi une file, un autre agent la prend et lit ce qu'en a dit le
  premier : « À faire », « En cours », « À relire » (Relecteur), « Relecture »,
  « Fait » donnent une chaîne.
- La carte montre qui y travaille, qui s'est arrêté sans rendre sa tâche, qui est
  bloqué, et ce qui a été dit à la fin.
- Déplacer une tâche la reprend à son agent. La remettre dans la file la redonne.

Un agent est libre s'il ne travaille pas, n'a pas de message en attente, n'est
pas en pause et ne tient pas déjà une tâche. Les agents jetables d'un flux ou
d'un tournoi ne comptent pas.

## 2. Pour l'agent

Il reçoit le titre, le détail et ce qu'en a dit l'agent d'avant, puis appelle
`finir_tache { resultat, bloquee? }`. Bloquée, la tâche reste où elle est, avec la
raison, et l'agent est libre. S'il finit son tour sans l'appeler, il garde la
tâche : l'humain peut lui répondre, et rien d'autre ne lui est donné.

Dans le fil, l'humain lit la première ligne de ce message (la tâche) ; la suite, qui
parle à l'agent, se déplie.

## 3. Garde-fous

- Rien n'est donné après un arrêt d'urgence (jusqu'à ce que l'humain écrive), ni
  dans un projet archivé, ni à un agent en pause, y compris pour son budget
  ([couts.md](couts.md)).
- Au plus cent tâches données par une carte sans que l'humain y touche : des
  agents qui se remplissent la file l'un l'autre finissent par s'arrêter. Le fil
  le dit ; ajouter ou déplacer une tâche relance.
- Dupliquer la carte ne donne pas deux fois une tâche déjà prise.

## 4. Moteur

- Tout est dans l'état de la carte : `tache:<id>` porte, en plus, `role`, `prise:
  { agent, nom, colonne, statut }` (`encours`, `attente`, `bloquee`, `faite`) et
  `resultat: { nom, texte }`. Une prise ne vaut que dans la colonne où elle a été
  écrite.
- `binome_core::modeles` décide (quelles tâches attendent, où elles vont) ;
  `binome-server/src/cartes/file.rs` accorde les cartes et les agents, à chaque
  tâche qui bouge, à chaque tour qui commence ou finit, à la fin d'une pause et à
  l'ouverture du projet. Un projet que personne n'a ouvert ne donne rien.
