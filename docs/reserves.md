# Fichiers réservés (chantier 16)

Quand plusieurs agents travaillent dans le même dossier, chacun dit sur quoi il
est, et les autres vont ailleurs. Dans sa propre copie de travail
([copies.md](copies.md)), un agent ne gêne personne ; réserver évite alors que
deux agents fassent le même travail.

## 1. Pour l'humain

- La carte Équipe montre, sous chaque agent, ce qu'il a réservé et pourquoi, avec
  de quoi le libérer. Dans la carte Code, un cadenas marque les fichiers et les
  dossiers réservés.
- Rien n'est bloqué : l'humain écrit où il veut. Si un agent écrit dans un
  fichier qu'un autre a réservé, le fil le dit aussitôt, une fois, et les deux
  agents le lisent au début de leur prochain tour.
- Une réservation se libère quand l'agent le dit, quand l'humain le dit, quand
  l'agent quitte le projet, ou après une heure sans tour de cet agent (réglage
  « Fichier réservé : se libère après », de l'application et du projet ; `0` :
  jamais).

## 2. Pour l'agent

- `reserver_fichier { chemins, pourquoi? }` : un dossier vaut pour tout ce qu'il
  contient. Si un autre agent tient déjà un des chemins, rien n'est réservé et la
  réponse dit qui, et pourquoi. Cent chemins au plus par agent.
- `liberer_fichier { chemins? }` : sans chemins, tout.
- Au début de chaque tour, il lit ce que les autres ont réservé.

## 3. Moteur

- `binome-server/src/code/reserves.rs`. En mémoire : un moteur relancé les
  oublie, comme les tours qu'elles protégeaient.
- Une écriture est vue quand un outil de l'agent cite le fichier, comme pour les
  versions ([code.md](code.md)). Une commande qui écrit sans le dire ne l'est pas.
- `GET /api/projects/{id}/code/reserves`, et `DELETE` avec `?agent=&chemin=`.
- Message `code` avec `"reserves": true` : la liste est à relire.
