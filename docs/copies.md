# Copies de travail (chantier 16)

Un agent peut travailler dans sa propre copie des fichiers du projet. Plusieurs
agents avancent alors en même temps sans se gêner, et leur travail n'entre dans
le projet qu'une fois accepté, d'un bloc, en une version qui s'annule.

## 1. Pour l'humain

- **Régler.** « Dossier de travail des agents » (`workspace`), aux trois
  niveaux : application, projet, agent. Au départ, `shared` : tous dans le
  dossier du projet pour le fil principal, et un dossier par autre fil
  ([partage-fils.md](partage-fils.md)). `project` : tous dans le dossier du
  projet, quel que soit le fil. `copy` : une copie pour chaque agent dans chaque
  fil, créée au début de son tour suivant.
- **Relire.** Dans la carte Code, l'onglet « Copies » montre chaque copie : son
  agent, ce qu'il a changé, et de combien de fichiers le projet a avancé depuis.
  Le nombre à côté de l'onglet compte celles qui attendent d'être relues. Un
  fichier s'ouvre sur sa différence, et ses lignes se commentent à l'agent.
- **Reprendre.** « Tout reprendre », ou « Reprendre ce fichier ». L'avis propose
  « Annuler » ; la version reste dans l'onglet « Changements ».
- **Mettre à jour.** Apporte dans la copie ce qui a changé dans le projet. Un
  changement au même endroit laisse des marques de conflit dans le fichier de la
  copie, jamais dans celui du projet : l'avis propose de les confier à l'agent.
- **Effacer.** Le travail pas encore repris est perdu, après confirmation.
  L'agent repart d'une copie neuve au message suivant.
- Rien de tout cela pendant que l'agent travaille : il faut attendre la fin de
  son tour, ou l'arrêter. Il apprend ensuite ce qui a été fait de sa copie.

## 2. Pour l'agent

Sa consigne lui dit qu'il est dans sa copie. Il a trois outils de plus :

| Outil | Effet |
| --- | --- |
| `etat_copie` | ce qu'il a changé, et si le projet a avancé |
| `mettre_a_jour_copie` | reprend ce que le projet a changé |
| `rendre_copie { resume, fichiers? }` | demande à faire entrer son travail dans le projet (approbation `merge`, voir [securite.md](securite.md)) |

- `rendre_copie` vérifie d'abord que tout peut entrer : un conflit se dit à
  l'agent sans déranger l'humain.
- Ce qui a été montré est ce qui entre : si un fichier change entre la demande et
  l'accord, la reprise est refusée.
- `commiter`, `pousser`, `recuperer`, `demander_avis`, `tester_version` et `diagnostics` ne voient que le projet : refusés
  dans une copie, avec la marche à suivre.
- Les dossiers supplémentaires sont en lecture seule : ce qui s'y écrirait ne
  passerait par aucune relecture.
- Les recettes (voir [apercu.md](apercu.md)) se lancent dans la copie, à part de
  celles du projet : « nom · Agent ». `deployer` y est refusé.
- `ouvrir_fil { copie: true }` fait travailler l'agent choisi dans une copie, dans
  ce fil seulement ([fils.md](fils.md)).

## 3. Comment c'est fait

`<projet>/copies/<clé>/` contient ce qui suit. La clé est l'id de l'agent dans
le fil principal, et `agent@fil` dans un autre fil.


- `travail/` : ce que voit l'agent, monté sur `/projet` en conteneur ;
- `base/` : le projet tel qu'il était à la dernière mise à jour. Elle dit ce que
  l'agent a changé, et ce que le projet a changé depuis ;
- `copie.json` : le nom de l'agent, la date, et ce qu'il lui reste à apprendre.

**Pourquoi pas un `git worktree`.** Le travail en cours n'est pas toujours
commité, et un projet n'a pas toujours de dépôt. Un arbre de travail Git
partagerait aussi le dossier `.git` du projet avec un conteneur qui peut y
écrire. La copie marche pour tout projet, et ne donne accès à rien de plus.

- **Ce qui est copié.** Les fichiers que la carte Code montre : hors
  `.gitignore`, `.git` et dossiers fabriqués. Le système de fichiers partage les
  contenus quand il sait le faire. Un projet trop grand pour être parcouru en entier refuse la copie
  plutôt que d'en faire une incomplète.
- **Reprendre.** Un fichier que le projet n'a pas touché est pris tel quel ;
  touché des deux côtés, il est fusionné à trois. Un seul conflit, et rien n'est
  écrit. Un fichier avec des marques de conflit n'entre pas.
- **Liens.** Un lien symbolique ne revient pas dans le projet.
- **Durée de vie.** La copie d'un agent retiré reste tant qu'il y a du travail à
  relire. Vide, elle s'efface.
- Les copies n'entrent pas dans les sauvegardes ; restaurer un projet les garde.

## 4. Routes

Sous `/api/projects/{id}/code/copies` :

| Route | Effet |
| --- | --- |
| `GET /` | `[{ id, nom, quand, fichiers, retard, sceau, probleme?, vivant, occupe }]` |
| `GET /{copie}/fichier?chemin=` | l'avant (`base`) et l'après (la copie) |
| `POST /{copie}/reprendre { chemins?, sceau? }` | les fichiers repris ; 409 s'il y a un conflit, ou si le sceau n'est plus celui de la copie |
| `POST /{copie}/mettre-a-jour` | `{ repris, conflits, gardes }` |
| `DELETE /{copie}` | efface |

409 aussi tant que l'agent travaille. L'événement `code` porte `copies: true`
quand l'une d'elles a changé.
