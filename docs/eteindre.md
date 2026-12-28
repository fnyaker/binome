# « J'éteins mon PC »

Un PC relié ([connecteur.md](connecteur.md)) où travaillent des agents peut s'éteindre sans rien perdre, et sans attendre qu'ils aient fini.

## Pour l'humain

- Dans Réglages, « Machines », **« J'éteins ce PC »** : au PC du serveur, ou depuis un téléphone marqué « À moi ».
- Sur le PC lui-même : `binome connecter --eteindre`, dans un autre terminal que celui qui tourne.

Binome montre le projet en cours d'envoi, puis « Tu peux éteindre ce PC » avec la liste de ce qui reste dessus et pourquoi : un fichier trop gros, un secret, un travail à mélanger à la main.

| Ce qui coince | Ce que Binome propose |
| --- | --- |
| un programme ne se fige pas, un envoi échoue | la raison, « Réessayer », « Arrêter quand même », « Renoncer » |
| un envoi dure plus de 15 s | depuis combien de temps, « Arrêter quand même » |

« Arrêter quand même » (`--eteindre --forcer`) ne perd rien : ce qui n'est pas parti reste dans la copie du PC, et revient quand il est rallumé. « Renoncer », ou « Le remettre au travail », rend le PC aux agents.

Lancé du PC, l'ordre termine aussi `binome connecter`. Lancé de Binome, le PC reste relié, sans travail, jusqu'à ce qu'on l'éteigne ou qu'on le remette au travail.

## Le tour coupé

Il recommence, et l'agent reçoit ce qu'il avait déjà fait ([pannes.md](pannes.md)) :

| L'agent | Son tour |
| --- | --- |
| peut travailler ailleurs | reprend sur une autre machine, ou au serveur |
| est lié à ce PC, avec un modèle de secours | reprend avec ce modèle |
| est lié à ce PC, sans secours | attend son retour, et le dit |

Binome ne passe jamais de lui-même à un modèle que l'humain n'a pas mis dans les secours. Un agent qui préfère ce PC et a repris ailleurs y reste jusqu'à sa prochaine session (`/vider`, un réglage changé) : la mémoire de sa conversation est là-bas.

**Un PC éteint sans prévenir** donne la même reprise. Ce que l'agent avait écrit depuis le dernier échange (une minute au plus) manque au serveur jusqu'au retour du PC, où il revient par un échange ordinaire. S'il touche aux mêmes endroits que le travail fait entre-temps, il attend sur le PC, entre des marques de conflit.

## Déroulement

1. Plus rien de neuf ne part vers ce PC : sa place est éteinte, et un lancement en cours y est refusé.
2. Projet par projet : ses conteneurs se figent, puis le dossier fait un dernier échange ([miroir.md](miroir.md)). Un fichier ne change donc pas pendant l'envoi.
3. Les conteneurs du projet s'arrêtent sans être relâchés : rien ne s'écrit après l'échange.
4. Quand il n'en reste plus, le PC peut s'éteindre.

**Figer** envoie un signal d'arrêt (`STOP`) aux programmes des sous-conteneurs, depuis le conteneur de projet (`binome-maitre geler`). Une pause du moteur demanderait un administrateur sous les groupes de contrôle v1. Podman, lui, continue : il sait encore retirer un conteneur figé. Le gel dure autant que le flux qui l'a demandé ; un lien coupé le relâche.

## Moteur

| Pièce | Rôle |
| --- | --- |
| `binome-server/src/machines/arret.rs` | les étapes, ce qui bloque, ce qui reste |
| `binome-server/src/chat/pannes.rs` | la reprise du tour (`reprendre_ailleurs`) |
| `binome-distant` | la trame `Gel`, le genre de flux `eteindre` |
| `binome/src/connecter/arret.rs` | la commande du PC ; elle parle à celle qui tourne par `~/Binome/connecteur/commande.sock`, en 0600 |

| Route | Rôle |
| --- | --- |
| `POST /api/machines/{id}/arret` `{ "forcer": bool }` | commence ; redemandé, recommence ce qui bloque, ou s'en passe |
| `DELETE /api/machines/{id}/arret` | remet le PC au travail |

`GET /api/machines` donne `arret` pour chaque machine. Un PC ne peut demander que son propre arrêt.

## Tests

`crates/binome/tests/connecter.rs` lance le serveur et le PC en deux programmes, avec de faux moteurs : arrêt demandé en plein tour, PC tué, conteneur qui ne se fige pas. Il compare les fichiers des deux côtés. Le gel est aussi essayé avec un vrai Podman 6.2 sans administrateur (`binome-distant/tests/ensemble.rs`, ignoré d'office).

Pas essayé : un vrai harness avec un compte, deux ordinateurs, macOS.
